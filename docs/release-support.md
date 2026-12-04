# Release support and verification

A historical check applies to its recorded build. A release must cite the exact assembly and platform artifacts used for its own qualification. Use the [install and connections guide](release-guide.md) for prerequisites and the [qualification runbook](../tests/release-qualification/runbook.md) for the combined replay.

| Area | Measured scope | Remaining boundary |
| --- | --- | --- |
| Installation and recovery on Windows ARM64 | The installed desktop and CLI program files, standard-user default paths, retained data and rollback were checked. [Installed package data check](https://github.com/Ejupi-Labs/kareero-harness/actions/runs/46924858592) | A normal installed window under the isolated standard account is unverified. The package is unsigned. |
| Installation and recovery on Ubuntu ARM64 and x86-64 | Installed app entry and normal close, upgrade and rollback with retained data. [Installed Linux recovery](https://github.com/Ejupi-Labs/kareero-harness/actions/runs/46914302509) | A future distribution needs its own package and artifact record. |
| Installation and recovery on macOS 15 Apple Silicon | An installed app opened normally. Upgrade and rollback retained the saved draft. [Apple Silicon package check](https://github.com/Ejupi-Labs/kareero-harness/actions/runs/46885406066) | Signing, notarization and other Mac architectures remain unverified. |
| Browser listing delivery | Chrome and paired Firefox on Linux ARM64 delivered one reviewed listing in each measured case. The transferred item survived a desktop restart. [Browser coverage](../README.md#verified-browser-delivery) | Safari scope is the unsigned Apple Silicon build. Store installation, other browser pairings and application sending have separate evidence. |
| Local agent and vacancy tools | Earlier Windows observations retained an empty native result and, on a later build, a single exact saved vacancy after reopening. [Earlier application source](https://github.com/Ejupi-Labs/kareero-harness/commit/6be99280de6aec0d8222719c56ac8922a868af34) | A useful local model reply with the complete title and reference on the current candidate remains unverified. |
| AI subscriptions and API keys | The official Copilot runtime was refused while signed out on Linux x86-64 before a model session. OpenAI request formatting passed controlled transport checks. [Copilot verification](https://github.com/Ejupi-Labs/kareero-harness/actions/runs/47221509181) · [OpenAI request verification](https://github.com/Ejupi-Labs/kareero-harness/pull/15) | Authenticated use and billing with a production Copilot or OpenAI account remain unverified. |
| Gmail application delivery | Controlled Windows ARM64 observations covered approved submission and lost acknowledgement, with the reviewed attachments and original outcome on cold return. | Google OAuth and delivery to a real recipient remain unverified. |
| Career journeys | Returning applicant and first internship passed on the candidate. Career change retained a confirmed Employment fact and both directions across a restart. | Stop waiting before a search outcome remains unverified in the candidate journeys. |

## Candidate source and observed builds

The observations below use the application source at `6d5ab9f82c295ea286f0691b6e0643a9821450a4`. The release qualification is incomplete. Each observation keeps its original source and platform scope. [Public candidate revision](https://github.com/Ejupi-Labs/kareero-harness/commit/6d5ab9f82c295ea286f0691b6e0643a9821450a4)

### Career journeys and controlled applications

On Linux ARM64, Chrome delivered one reviewed synthetic Odoo listing. The same record and receipt survived **Review later**, reopening, an explicit link to the selected goal and a second reopening. This was a browser-to-inbox transfer.

On Windows ARM64, first internship retained the title after a failed save, saved it on one retry, and retained the confirmed Project fact, its source and the original empty search after reopening. The two controlled Gmail cases and first internship used the same executable with separate profiles. The accepted and response-loss cases each used the reviewed packet and two exact attachments, with zero submissions before approval and one POST after a durable claim. The accepted case retained its original receipt. The response-loss case retained the same uncertain attempt. Checking and reopening made no extra POST.

Career change retained confirmed Employment and both directions across reopening. The Windows search entered the connector once and saved one result. It recorded **Stop waiting** after the outcome. An initial Linux ARM64 observer did not establish the order of events. A separate, instrumented Linux ARM64 search saved one result and its observer timed out. The final ledger contained no Stop event. Stopping while a search is pending remains unverified.

### Local model reply

On an earlier Windows ARM64 build, a real Qwen2.5 7B turn retained one exact saved vacancy at cold reopen. Its reply reported one match, but omitted the complete title and listing reference. A separate earlier local turn returned an empty native result and reached its call limit. [Earlier application source](https://github.com/Ejupi-Labs/kareero-harness/commit/6be99280de6aec0d8222719c56ac8922a868af34)

The candidate’s Linux ARM64 Qwen3 runs installed the exact app in an isolated loopback scope and seeded a synthetic listing. The first stopped during goal setup. The second bound the app window and stopped during the first goal-opening checks. Both stopped before model inference or a saved-vacancy tool result. A faithful model reply and its appearance after reopening remain unverified on this candidate. [First guided-model run](https://github.com/Ejupi-Labs/kareero-harness/actions/runs/47242596799) · [Second guided-model run](https://github.com/Ejupi-Labs/kareero-harness/actions/runs/47246890072)

### macOS candidate package

The first macOS 26.7.2 ARM64 run reached the installed helper after the baseline and upgraded windows had opened normally and the draft had survived the upgrade. The helper verification failed and recovery after program damage was not reached. [First installed-package run](https://github.com/Ejupi-Labs/kareero-harness/actions/runs/47230256978)

The second run verified normal installed windows, the original draft after upgrade and rollback to the earlier bundle after deliberate program damage. The installed ARM64 helper created a synthetic Keychain entry. The verifier found its metadata and confirmed that the individual entry was absent after disconnect. The `security find-generic-password -w` read timed out. The verifier restored the original Keychain preferences. Removal of the temporary Keychain file could not be confirmed. Production API use on macOS, Developer ID signing and notarization remain unverified. [Instrumented installed-package run](https://github.com/Ejupi-Labs/kareero-harness/actions/runs/47235423389)

Safari coverage remains the unsigned Apple Silicon build of the containing app and embedded Web Extension. [Browser coverage](../README.md#verified-browser-delivery)
