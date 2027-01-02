# Reviewed campaign packet through Gmail

A person can take one saved original-document packet for a currently eligible, officially identified vacancy into the saved-goal application review. The handoff passes only the campaign, assessment and exact packet operation and digest. The review shows the source, single recipient, chosen Gmail account, subject, body and exact attachment names, sizes and digests. Approval and Send keep their existing separate actions. The review and cold status do not contact Gmail. This path does not use batch or delegated sending.

## Published destination

Use the matched Greenhouse posting content. Recognize an explicit single mailto target in visible Schema.org ApplyAction microdata or one explicit application instruction in a visible paragraph or mailto label. Exercise ordinary English and Italian instructions with a plain single mailbox. A text instruction must ask to send an application, CV or résumé to that address. An explicit application label can associate the single mailto target with the instruction when the containing visible block supports that reading. A standalone label inside a negated or unrelated instruction supplies no application email. Refuse ambiguous or contradictory targets, URI headers, escape sequences and multiple recipients. Generic mailto links, contact hints and directApply do not establish an email destination. Retain the bounded normalized excerpt, its native element locator and an evidence digest within the same retained publication and observation revision. Show the excerpt in the application review. The language of these source patterns does not change the goal criteria or the matching mandate. Keep the mailbox and excerpt out of matching text and other model inputs. Old observations remain readable and require separately evidenced destinations. Review, approval and Send must not fetch a new URL to repair missing evidence.

## Native handoff and send

The existing goal-agent review optionally accepts an exact campaign packet binding. Resolve the saved packet with the native current eligibility witness and `verify_for_claim`. Bind it, the official observation and the published mailbox to the durable review. The renderer may submit an address for comparison. Only the exact native published mailbox may become the envelope recipient. Revalidate the source and account before identity verification and again as the existing durable claim is committed. Reject stale or cross-goal data before dispatch. Include the same verified original byte buffers in the existing MIME transport, using their PDF or DOCX type. Follow the Gmail connector's size contract and the [file name rules](#file-names). Preserve old review digests and send behavior for legacy packets.

The type of a saved file comes from the format the document store holds for it, not from its name. A file whose name does not end in the matching `.pdf` or `.docx`, ignoring letter case, is refused as unsupported before anything is reviewed or sent. The same holds for an original approved for automatic delivery. Any name which passes the Gmail connector's contract is accepted, whatever words it holds. Every file saved before has a matching name and is accepted and refused as before.

Use the existing shared publication identity history gate and claim. A possibly dispatched operation stays uncertain, with the original attempt available after restart. A pending or uncertain claim cannot send again, including from another goal or channel. Readback uses the existing goal-agent status, without dispatch or a new OAuth grant. An authenticated Gmail acceptance records the provider reference and attempt, while delivery to the recipient remains unknown.

## File names

### A name chosen for a file

One native rule says which names a file may have when a name is proposed or chosen. Such a name is taken by Gmail, by a browser form, by a saved copy and by the document store.

- From 1 to 120 UTF-16 units and at most 255 bytes of UTF-8, ending included. With a `.pdf` ending, a name in Japanese therefore holds at most 83 characters before it.
- None of `< > : " / \ | ? * ;`, no control character, no line or paragraph separator and no character which sets the direction of text. Joiners, which some scripts need, stay.
- No dot or space at either end.
- No name Windows keeps for a device, such as `CON`, `NUL` or `COM1`, alone or before the first dot, in any letter case.

The rule narrows nothing for files which are already saved. The document store, forms and copies accept and refuse them as before.

### The proposed name

One function builds the name proposed for a document from the saved name of the person, the kind of document and the file type: `Maria-Rossi-CV.pdf`, `Maria-Rossi-Cover-letter.docx`. The person's own script and letters are kept. A direction character is dropped. Each run of spaces, hyphens, forbidden signs and control characters becomes one hyphen, and hyphens and dots at the ends are removed. A name which would be too long is cut between two visible characters, and the kind of document stays. A dot which would make Windows read a device name becomes a hyphen. Without a saved name, or when no letter or digit of it is left, the name is the kind alone: `CV.pdf` or `Cover-letter.pdf`. The person can change the proposal before a file is reviewed and sent. No page proposes or changes a name yet.

### What Gmail sends

A name of plain ASCII is accepted and written as before, byte for byte: at most 128 bytes, not blank, without a control character, `\ / "` or `;`. Any other name is sent when the rule for a chosen name allows it. Every other name is refused before a review or an approval is made, and nothing is sent.

A name which is not plain ASCII is written in the extended form of [RFC 2231](https://datatracker.ietf.org/doc/html/rfc2231): `filename*=UTF-8''`, with percent escapes for the other bytes, as the only file name parameter of `Content-Disposition`. A plain ASCII fallback stands in the `name` parameter of `Content-Type`, for a reader which cannot read the extended form. It does not stand beside `filename*`, because a mail reader which takes the first of the two would show the fallback. No line of the message is longer than 998 bytes.

## Verification

Use synthetic publication and original documents, normal review/approve/send/status entry points and a controlled mail transport. Check exact recipient, Gmail account generation, PDF and DOCX bytes, MIME types and attachment digests. Check an arbitrary contact, different recipient, stale packet digest and changed source, with zero submissions in those cases. Repeat the same send request after a simulated lost response and reopen status without another submission. Change the stored format of a saved file so that its name no longer matches it, and check the refusal. Verify one confirmed acceptance separately, with the same provider reference after reopen. Any qualification of the real account, vacancy, recipient or delivery is separate.

For file names, check the proposal for a 150-character saved name, a name with `s/o`, a device name and an empty one; that every proposal is an allowed name which the Gmail connector and the document store take; that a plain ASCII name gives the same attachment headers as before; and that a quotation mark, a semicolon, a line break and a direction character are refused. Read a built message with the longest allowed Latin, Arabic and Japanese names with two independent mail parsers. How Gmail and other mail programs show these names is tried with a real message to the person's own address, which is separate.

## Retained ATS assessment and packet selection

Keep official lookup, assessment, explicit retained adoption, packet review and application approval separate. Assessment alone does not appear in the packet picker. After a successful retained adoption the picker checks the same goal, current assessment digest and saved Selection. Packet review and delivery re-read the exact same adoption, source, selection and fact revisions. A stale or foreign adoption provides no eligible packet. Preserve the existing campaign search and Greenhouse paths. An adopted listing or public application link alone supplies no email destination. A source may supply a Gmail recipient only through the verified application instruction retained by that source adapter.

The local source join replay verifies the separate retained review and adoption handlers, selection digest and live eligibility checks, plus unchanged packet and MIME authorization. Qualify the combined application independently before any external use.

### Outbound message origin

The MIME message carries one From field containing the mailbox of the reviewed Gmail account. The connector checks the account generation and verifies the exact mailbox and Google subject using the refreshed credential before dispatch. Include one RFC 5322 origination Date with a time zone. The sender and date are native message fields. The independent receiver checks both in the raw bytes in each individual and delegated delivery test, including when its acknowledgement is lost. Checking the result after restart sends no new message.

[Gmail message format](https://developers.google.com/workspace/gmail/api/guides/sending) · [RFC 5322 message fields](https://datatracker.ietf.org/doc/html/rfc5322#section-3.6)
