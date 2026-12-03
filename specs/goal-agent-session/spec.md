# Goal agent session

## User experience

A person opens a career goal and resumes the same agent session. The session keeps their notes, selected vacancy, completed work and next step. Its plan shows search, assessment, materials, mandate, delivery and follow-up. Every step has a short reason and a linkable result when one exists. Closing the app or opening a different goal preserves the session and leaves the other goal's view independent.

The person can search saved vacancies, review an external search before it runs, and assess a saved vacancy against the goal. The agent uses the current goal, source evidence and confirmed profile facts. It distinguishes a match, a gap and an unknown. Source text and optional model suggestions are evidence or draft material. They cannot change permissions, dispatch tools or add confirmed facts.

The agent prepares a local application packet using confirmed fact revisions and the current vacancy evidence. The person reviews the CV and letter in the existing packet flow, corrects the draft and saves an explicit version. The agent carries that exact version into the application review. The review shows the sending account, recipient, subject, body, the files included, and the vacancy. A fresh explicit mandate is required to send. Preparing, editing or approving the review sends nothing by itself.

The person explicitly sends an approved application through their connected Gmail account. Kareero records an attempt before handing it to the connector. Repeated clicks, repeated requests and reopening the app do not repeat the external send. The resulting status distinguishes sent, known not sent and uncertain. On uncertainty, the person can check the same attempt without another send. If the connector cannot settle it, the application stays uncertain. A known refusal before submission can be followed by a fresh reviewed mandate. The person can record replies and reminders against the original sent application. Reminders are local and do not send mail.

## Functional requirements

- One durable session per saved goal. Reads work offline and opening the session does not contact a connector. Every mutation is scoped to the goal, carries a request ID and uses the expected session revision. A repeated request with the same input returns the current session without repeating its effect. Reusing the request ID for different input is rejected.
- The plan and activity list reflect persisted tool outputs and receipts. Search, assessment and material preparation use typed tool intents and existing native storage or evidence services. External lookup requires explicit approval of the provider, operation and fields to be sent. A source receipt identifies when external evidence was observed.
- The application packet is made from the exact selected posting and confirmed fact revisions. Material readiness is bound to the reviewed packet version. If the posting, packet or confirmed facts change before send, the mandate must be reviewed again. The runtime validates these references independently of the renderer.
- Dispatch requires a current, unrevoked mandate for exactly one bounded application. The backend validates ownership, account state, recipient and content again before claiming the attempt. The account, vacancy identity, recipient, packet version and reviewed content are recorded under native control. Equivalent sends for the same sending account, posting and recipient are refused even when they originate from separate goal sessions.
- A crash or failure after the durable claim is uncertain unless the connector gives affirmative evidence of a pre-submission refusal. Reconciliation checks the original attempt and exact sending account. A failed or empty search alone cannot authorize another send. No automatic retry occurs after the connector may have accepted the message.
- Follow-up entries and reminders persist locally. Mailbox access, if offered, has separate connector consent and uses the confirmed application and account. A later outbound message requires its own review and authority.

## Acceptance

1. Save two goals. Record context and run a local tool in one. Close and reopen the app. The original goal resumes the same plan and result; the second has neither. A stale revision and a conflicting request ID leave the saved session unchanged.
2. With no network, search saved vacancies, assess source evidence and start or open the packet flow. Unknown evidence remains unknown. Select a confirmed fact, then change its revision. The old review cannot become sendable. Refuse an external search until its exact request is reviewed and approved, then retain the authorized request's receipt.
3. Use a synthetic vacancy, facts and account with a controlled mail connector. Review and approve the exact payload. Approval alone has zero dispatches. Click Send twice and replay after reopening. The connector sees one submission. Confirm its receipt and see the same application in follow-up. A different goal pointing at the same posting cannot cause a duplicate through the same account and recipient.
4. Withhold the connector response after possible submission. The session shows an uncertain outcome. Reload and check the same attempt. An affirmative sent receipt settles it as sent. An empty lookup keeps it uncertain. Simulate a known pre-submission refusal and confirm that a fresh review is required before a new attempt. Changing or revoking a mandate before its claim prevents dispatch.
5. Add a synthetic reply note and reminder after confirmation. The original application and its latest follow-up remain visible after restart and no additional mail is sent.

## Boundaries

Kareero's native runtime owns the session, revisions, reviews, mandates and delivery attempts. The renderer shows the plan and issues typed commands. Configured connector code owns credentials, provider identity and transport. Tests use synthetic data and controlled connectors. Existing offline goal, packet, portal and follow-up flows remain available.
