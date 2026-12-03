# Qualify one release assembly

Use a clean checkout of the exact assembled revision and the tested distribution for each platform. Keep revisions, artifact hashes and private machine receipts as separate records. The same journey uses the same desktop artifact and app-data profile through every restart. Use a fresh profile for each different journey and for each controlled delivery outcome. Before starting any normal app or browser, make sure that its test account, synthetic data and transport are available. Each receipt records witnessed steps in order. Write a failed or incomplete receipt at the last observed stage when a check stops early.

## Run the focused checks first

From the assembled checkout, use its locked dependencies and run the focused tests for the changed component. For an assembly that includes the agent, connection status and Gmail components, these commands exercise their test boundaries. The distribution and ordinary UI observations follow separately.

```console
npm ci
npm run check
npm test -- src/agent-session.test.ts src/connection-settings.test.ts
cargo test --manifest-path src-tauri/Cargo.toml --locked -p kareero --lib goal_agent
cargo test --manifest-path src-tauri/Cargo.toml --locked -p kareero --test renderer_command_permissions
cargo test --manifest-path src-tauri/Cargo.toml --locked -p provider-connections
python -B -m unittest discover -s tests/browser-pairing -p 'test_*.py' -v
```

Run the browser checks with the candidate's receiver configured according to the test environment when that path is in scope. Use the actual installed package and browser build for a pairing claim. Use the [Linux installation procedure](../../tools/distribution/linux-install.txt) for owned registration and removal. Retain the already observed build and profile qualifiers for earlier receipts. Repeat only changed or still-open owner actions after these gates pass. Automated renderer, storage and controlled transport tests support their own components.

## Run the journeys

| Journey and step | Starting action and observation to retain |
| --- | --- |
| `returning-applicant` · `save-goal` | From **Today → Create a goal**, save a synthetic research-operations goal with title only and record the saved goal ID. Quit normally. |
| `browser-send` | In a real paired browser, open the controlled synthetic listing, choose **Read**, and review source, link, excerpt and observation time. For a new release qualification, choose **Send to Kareero** once only after the owner has authorized that isolated transfer. Record the operation, native commit receipt and a digest over the full original observation including time. |
| `defer-cold` | In **Browser inbox** match the same receipt and observation. Choose **Review later**, quit normally and reopen the same profile. The original item remains unassigned. |
| `link-cold` | Explicitly choose the saved goal and link once. Quit normally. At the next open, verify the same receipt, source corpus and original timestamp under that goal. The fixture and browser stay isolated. |
| `career-change` · `confirm-employment` | From **Today**, save the goal and create a sourced synthetic Employment fact. Confirm it and reopen the same saved goal and fact after a normal close. |
| `comparison-cold` | Open **Compare directions**, use that confirmed fact and enter two distinct sourced alternatives with open questions. Choose **Keep both open**. Cold reopen both alternatives and the same fact. |
| `interrupted-search-cold` | On that saved goal, review the delayed controlled search inputs, authorize once and observe one connector entry. Stop waiting before the outcome, then cold reopen. Record the exact attempt and preserved scope. A late outcome must create no duplicate entry. |
| `first-internship` · `failed-save-retry` | Start with a synthetic title and blank aim in a disposable profile. Use the existing controlled independent writer to block one save. Verify the retained title and zero writes, release the writer, retry once, then cold reopen the same goal. |
| `confirm-project-cold` | Review a sourced synthetic Project fact and check that it is still a draft before confirmation. Confirm the fact and reopen it. Leave the model and application untouched in this profile. |
| `empty-search-cold` | Use the controlled local vacancy fixture with the location left open after review. Confirm the original empty result and reopen the same attempt. |
| `local-model` · `nonempty-tool` | In a new ordinary desktop profile, use an owned saved synthetic listing and a confirmed sourced fact. Open the saved-goal session and observe one local tool execution with a non-empty result bound to that vacancy. Record whether the model proposed the tool or the user selected it. Verify the confirmed fact and source separately from the model's words. |
| `local-reply-cold` | Use a real local model with network egress disabled. Verify that the request after the tool receives the exact saved result and produces a useful reply grounded in it. For a reviewed native search this can be the first model call. Close normally and confirm that the original result and reply are visible after reopening. Record hashes over the same representations at each boundary. |
| `controlled-application` · `reviewed-packet` | Prepare the two editable documents and save a reviewed version tied to the selected saved vacancy and confirmed fact in this controlled profile. Compare both exact attachment hashes. Review the synthetic recipient and scope. Before approval the controlled transport must have zero posts. |
| `accepted-cold` | After separate review and explicit authority, submit once to the owned controlled receiver. Observe the durable claim before the post. Verify the actual recipient, document hashes and original receipt, quit normally, then cold reopen that exact attempt and receipt. |
| `response-loss` · `uncertain-cold` | Use a separate profile and synthetic attempt. The controlled receiver accepts and records one complete request, then drops the response. Verify that Check and a normal cold reopen preserve the original uncertain attempt and produce zero additional posts. |
| `windows-standard-window` · `installed-window` | Use a disposable guest with a non-elevated standard user, loaded profile and interactive Default desktop. Verify the exact installed program path and bind its ordinary foreground window to the installed executable. Close normally and confirm process exit. Leave the row unmeasured when the guest prerequisites cannot be established. |

Use a package and transport that can exercise the requested step from the required assembly. Record a separately built endpoint override with its own controlled artifact hash. Use the ordinary build for inference and the controlled build for first-internship and the two delivery outcomes. A browser receipt from a different assembly, or a copied store, can corroborate an individual step. The full returning-applicant row requires the original real paired transfer and the same desktop artifact and profile. Run any response-loss or additional provider cases separately, with their own authority and facts.

## Prepare a private matrix

Use Python 3.11 or later and Git. The checker consumes records from the test owner. It validates their file hashes, types, continuity and bindings. An operator or existing observer establishes the real-world action described by the record. Keep the matrix, raw receipts and artifact references in private test storage.

```json
{
  "version": 1,
  "assembly": {"revision": "<git commit>", "tree": "<git tree>"},
  "artifacts": {
    "linux-desktop": {"path": "<local distribution>", "sha256": "<distribution hash>"},
    "browser-companion": {"path": "<local companion package>", "sha256": "<companion hash>"}
  },
  "journeys": {
    "returning-applicant": {
      "desktop": "linux-desktop",
      "companion": "browser-companion",
      "profile": "isolated-returning-profile",
      "receipts": {
        "save-goal": {"path": "<private step receipt>", "sha256": "<receipt hash>"}
      }
    }
  }
}
```

Resolve relative paths from the matrix file. Use a verified `desktop` artifact label for each journey. The desktop artifact for `first-internship`, `controlled-application` and `response-loss` stays the same while their profiles differ. In the actual private matrix replace placeholders with full lowercase hashes. An absent journey or step remains unmeasured.

A receipt object has `step`, `tree`, `desktop_sha256`, `companion_sha256`, `profile`, `method`, `status` and `facts`. For the browser step use `paired-browser` and that companion's SHA-256. Use `controlled-desktop` for delivery, `real-local-model` for the local reply, `installed-desktop` for the additional Windows row, and `desktop` for the other steps. All other receipts use `null` for `companion_sha256`. `status` is `pass`, `failed` or `incomplete`. The exact accepted fact keys and types are in [the checker](check.py). Keep identifiers opaque and use matching IDs or digests across related steps. Use an empty object for the facts of an incomplete step when no fact is available.

```console
python -B -m unittest discover -s tests/release-qualification -p 'test_*.py' -v
python -B tests/release-qualification/check.py --checkout <assembly-checkout> --matrix <private-matrix.json>
```

A pass exits `0`, incomplete evidence exits `1`, and failed or invalid evidence exits `2`. The optional Windows row is reported separately. Use the summary with the [public verification matrix](../../docs/release-support.md) when deciding what the release can claim.
