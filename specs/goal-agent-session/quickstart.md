# Verify saved manual search and inspection

Run these checks on the implementation candidate. Record its full source revision, the OS, test commands, and for installed testing the artifact identity and executable lifecycle. Use synthetic data and a disposable local profile. Keep test credentials and raw private evidence outside the checkout.

## Automated candidate checks

From the repository root, use the toolchain versions and native prerequisites in the [Checks workflow](../../.github/workflows/check.yml) and [repository README](../../README.md).

```sh
npm ci
npm run check
npm test -- src/manual-listings.test.ts src/agent-session.test.ts
npm test
npm run build
cargo test --manifest-path src-tauri/Cargo.toml --locked -p kareero --lib goal_agent::tests::
cargo test --manifest-path src-tauri/Cargo.toml --locked -p kareero --lib manual_listings::tests::
cargo test --manifest-path src-tauri/Cargo.toml --locked -p kareero --lib listing_review::tests::
```

In the native suites, exercise the existing save/link and v1 Browser receipt paths, alongside Panta and adopted official campaign records. Use distinct same-title identities, foreign and unassigned manual records, and more than 20 later nonmatching manual records ahead of a match. Verify the blank query, combined cap, deterministic ties, missing and unreadable stores, and older linked records. Exercise direct search, an authorized reviewed model search and an authorized model-led tool search. Capture the controlled wire and check that manual summaries contain only the existing five fields, with the established limits. Refuse native manual selection, assessment and preparation attempts without changing existing work or recording application authority.

For the renderer tests, check the exact requested goal and listing, missing, mismatched and stale detail responses, read failure followed by retry of the same search, successful empty search, retained query and prior results, and focus on View, Back and the results heading fallback. Count command invocations and assert the local journey issues no model, provider, assessment, packet, navigation or submission calls.

## Installed desktop check

1. Use the normal installed Harness candidate in an authorized interactive desktop. Prepare two saved goals. Save and explicitly link a synthetic manual listing to one goal, with a long URL and multiline excerpt. Save similar records for the other goal and no goal. Use a valid v1 Browser Inbox fixture and explicitly assign a same-title observation to the first goal. Prepare an existing eligible selection and packet through the supported fixture flow. Retain the receipt, source identities and times, and the original selection and packet references. A receipt-backed fixture verifies this Harness slice. Live paired browser delivery is tracked separately.
2. With no model connected, open the first goal's agent session. Search from Opportunities using the keyboard. Observe the count or empty result, keep focus on the initiating control, and confirm the same-title rows have distinct source labels and that the manual action's accessible name identifies the correct result. Open **View saved listing**, compare the literal stored values and **Entered in Kareero** time, then choose **Back to saved results**. Verify focus reaches the detail heading on open and the same result action on return, and compare the prior selection, assessment and packet with their original state. Check the fallback to the results heading when the originating row is absent in a controlled renderer case. Verify wrapping, visible focus and action reachability at 600 × 480 with 200% text scaling in both light and dark themes. Record the observed names, status, focus and layout.
3. Switch goals during a controlled delayed detail read. Verify that foreign evidence does not appear and the other goal's prior selection stays intact. Use a controlled store-read failure or a disposable fixture with unreadable manual storage to check the search error, retained terms, earlier-result label when applicable, and retry after the storage is restored. Check a successful search with no matches separately.
4. End the installed process normally and reopen the same profile in a new process. Verify the original search result is present and the same read-only detail can be opened from it without rerunning the search. Compare exact identities, time and literal fields, and confirm zero external effects. Record both process identities and the before/after state. A reopened in-process test store is supporting persistence evidence.

Record a per-criterion verdict against [SC-001 through SC-004](spec.md#success-criteria). The tests above verify the candidate after implementation. A candidate build or a run of a different desktop revision supplies separate evidence.

## Verify overlapping application claims

1. Use a disposable profile, separate goals and attempts, and one synthetic posting. Initialize the ordinary history. Start the genuine mail claim and portal claim together. Require exactly one success and one refusal. During this overlap accept only a proved duplicate or unavailable store. Verify the one durable row matches the winning attempt, goal, channel, posting, destination and unsettled state. From a clean read repeat the losing request. It must now report a duplicate and preserve the original row.
2. Hold the original mail transaction after inserting its row. Confirm the real rollback journal exists. On another thread request the same posting through the other channel. Verify an unavailable store, no second reservation and no side effects on the writer. After commit and close, verify the journal is gone. Check the exact original row and the definite duplicate refusal.
3. Independently force rollback after the same overlapping refusal. After the writer closes verify the journal is gone and the original reservation is absent. A fresh deliberate use of the same portal request succeeds once. Verify its exact row, then confirm a competing request is a duplicate.
4. Use no scheduling sleeps, retries until passing, real destinations or transports. A generic unexpected error, more than one success, two refusals in the clean simultaneous case or a missing original fails. Keep existing unexplained sidecar controls. Run the focused cases, locked native workspace tests, all-target lint and the hosted Linux and Windows ARM64 jobs.

## Record and reopen two replies

1. Use a synthetic saved goal with two same-title applications accepted through the native mail test seam and an uncertain sibling. Keep the first application's note and reminder, a pending composition with selected documents and known provider counters. Disconnect the account. Open the saved goal's **Agent → Applications** and check the visible recipient, subject, account, packet and acceptance evidence. The uncertain attempt still offers its original Check.
2. On the older application cancel one report. Record a Reply with no day, then an Interview invitation with a day and note. Check type, optional day, order, local recording time, attribution and the unchanged original. Save a follow-up and enough unrelated events to trim the activity list. Reopen in a new reader and verify the reports remain separate. Verify another goal with a lookalike application has neither report.
3. Lose a successful response. Check only that request. Replay it and compare counts. Try an intentionally separate identical report, a reused request with changed payload, a stale revision, competing requests, a wrong goal, claim, digest, account generation, receipt, conflicting reservation and an unconfirmed attempt. Test leap days, note limits, malformed stored proofs, an earlier schema and a failed first write. Unavailable data must not be presented as a verified empty history.
4. In the actual mounted screen, keep a second draft and mail composition while a reply is pending. Exercise delayed success, refusal, malformed evidence, passive recovery, deliberate retry, Back and reopen. Check keyboard navigation, one activation for a held key, focus, selection, readable status and compact and wide layouts at normal and doubled text size. Verify no inbox access, sends, provider requests, model sharing or changes to approval, application, evidence or follow-up. Record which visits used controlled data and which ran in an installed desktop.
