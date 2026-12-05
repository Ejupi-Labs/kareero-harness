# Verify a campaign application at the recipient

Use the [installed application acceptance procedure](../../specs/persistent-campaigns/contracts/installed-application-acceptance.md) for the UI, package identity and restart checks. This helper reads one native SQLite application and the delivered bytes in a dedicated recipient Maildir. It has no send, revoke, retry, mailbox synchronization or publication operations.

## Prepare the private case

Use a fresh recipient folder dedicated to this case, populated by the recipient's mail service or an independent, complete mailbox sync. Check that the sync is current at each step. If receiving or synchronization is unavailable, the step is incomplete. Put the exact original documents and a UTF-8 `case.json` in a separate private folder. Enter these fields from the controlled case, official posting, shortlist and saved packet records.

| Field | Value |
|---|---|
| `goalId`, `campaignId`, `assessmentId`, `verificationId` | Exact UUIDs for the selected, currently eligible official posting |
| `packetVersionId` | The saved packet operation's version UUID |
| `sourceUrl` | The retained official posting's exact URL |
| `sender`, `recipient` | The authorized sender and a different QA address explicitly published by the posting |
| `subject`, `body` | The unique synthetic subject and exact message, including any line breaks |
| `documents` | Array of original filenames in the order shown in the individual review |

Use a fresh private output directory. Set `$caseFile` to the case JSON, `$database` to the disposable OS user's `goal-agent.sqlite3`, `$maildir` to the dedicated receiving Maildir with `new` and `cur`, and `$evidence` to that output directory. Keep these paths outside the source checkout. Invoke the following command separately at each UI stage, substituting the stage name.

```powershell
python -B tests/application-delivery/installed_mail_acceptance.py review --case $caseFile --database $database --maildir $maildir --evidence $evidence
```

1. **review**. Open the reviewed application before clicking approval. The recipient folder must be empty.
2. **approved**. Click the individual approval, inspect the displayed approved application and capture this stage before sending. The recipient folder must still be empty.
3. **sent**. Send once in the application, observe the provider's acceptance and wait for the real message in the dedicated recipient. Capture the state and the received bytes. If delivery is uncertain, keep that outcome and the previous evidence.
4. **cold**. Quit the app, observe process exit, reopen the same installed executable, open the same goal and observe the saved outcome. Capture the result again. The native attempt, provider reference, review and single received message must match.

Each successful capture creates a new file without overwriting existing evidence. A failed stage exits nonzero and withholds its success file. Preserve the observed UI evidence and the reason the run stopped. The comparator cannot independently attest the Windows process restart, the UI, ownership of the mailbox or completeness of a local sync.

The tooling regression uses isolated temporary data and does not send anything:

```powershell
python -B -m unittest discover -s tests/application-delivery -p test_installed_mail_acceptance.py -v
```
