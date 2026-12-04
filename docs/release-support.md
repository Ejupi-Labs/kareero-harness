# Release support and verification

A historical check applies to its recorded build. A release must cite the exact assembly and platform artifacts used for its own qualification. Use the [install and connections guide](release-guide.md) for prerequisites and the [qualification runbook](../tests/release-qualification/runbook.md) for the combined replay.

| Area | Measured scope | Remaining boundary |
| --- | --- | --- |
| Installation and recovery on Windows ARM64 | The installed desktop and CLI program files, standard-user default paths, retained data and rollback were checked. [Installed package data check](https://github.com/Ejupi-Labs/kareero-harness/actions/runs/46924858592) | A normal installed window under the isolated standard account is unverified. The package is unsigned. |
| Installation and recovery on Ubuntu ARM64 and x86-64 | Installed app entry and normal close, upgrade and rollback with retained data. [Installed Linux recovery](https://github.com/Ejupi-Labs/kareero-harness/actions/runs/46914302509) | A future distribution needs its own package and artifact record. |
| Installation and recovery on macOS 15 Apple Silicon | An installed app opened normally. Upgrade and rollback retained the saved draft. [Apple Silicon package check](https://github.com/Ejupi-Labs/kareero-harness/actions/runs/46885406066) | Signing, notarization and other Mac architectures remain unverified. |
| Browser listing delivery | Chrome and paired Firefox on Linux ARM64 delivered one reviewed listing in each measured case. The transferred item survived a desktop restart. [Browser coverage](../README.md#verified-browser-delivery) | Safari scope is the unsigned Apple Silicon build. Store installation, other browser pairings and application sending have separate evidence. |
| Local agent and vacancy tools | On Ubuntu x86-64, a guided desktop search with Qwen3 4B found one saved vacancy. The result and faithful reply were visible after reopening with the worker stopped. [Local model observations](#local-model-reply) | The Windows ARM64 candidate’s smaller model repeated field labels. The Linux ARM64 desktop case remains incomplete. |
| AI subscriptions and API keys | The official Copilot runtime was refused while signed out on Linux x86-64 before a model session. OpenAI request formatting passed controlled transport checks. [Copilot verification](https://github.com/Ejupi-Labs/kareero-harness/actions/runs/47221509181) · [OpenAI request verification](https://github.com/Ejupi-Labs/kareero-harness/pull/15) | Authenticated use and billing with a production Copilot or OpenAI account remain unverified. |
| Gmail application delivery | Controlled Windows ARM64 observations covered approved submission and lost acknowledgement, with the reviewed attachments and original outcome on cold return. | Google OAuth and delivery to a real recipient remain unverified. |
| Career journeys | Returning applicant and first internship passed. Career change retained the confirmed Employment fact and both directions. A separate Windows build with a 30-second controlled fixture delay recorded Stop before one late result, which was retained after reopening. | Stop during the ordinary eight-second fixture window and timing with a real connector remain unverified. |

## Candidate source and observed builds

The combined qualification matrix uses `6d5ab9f82c295ea286f0691b6e0643a9821450a4` as its application source baseline. All fifteen required qualification steps passed on their recorded artifacts. The original checker ran on the hosted runner for the two x86-64 desktop model steps against the installed ELF, and locally for the other journeys against their retained artifacts. A single local replay would require the hosted ELF and full receipts, which the runner removed when it closed the test scope. The optional installed standard-user window check remains unmeasured. [Public candidate revision](https://github.com/Ejupi-Labs/kareero-harness/commit/6d5ab9f82c295ea286f0691b6e0643a9821450a4)

The product code and tests at main revision `f4f800285c2fe66688eaaca80286b5d821f7a0a1` match the measured source. The Git diff contains only the README, the terminal-connection specification and the terminal user guide. The observations remain pinned to the revision that was built and run. [Earlier main revision](https://github.com/Ejupi-Labs/kareero-harness/commit/f4f800285c2fe66688eaaca80286b5d821f7a0a1)

### Copilot adapter update

Main revision `da3dbc3693c03fc759b08e211aea2c867a408f2b` changes the Copilot adapter to require the authenticated GitHub CLI channel for `github.com`. The official ARM64 CLI invoked a synthetic `gh` in two isolated offline runtime homes. The invalid synthetic token left the runtime signed out. The adapter checks used synthetic identities and transport. Authenticated subscription use and billing remain unverified. The candidate journey and package observations retain their original executable revisions. [Copilot adapter change and verification](https://github.com/Ejupi-Labs/kareero-harness/pull/18)

### Career journeys and controlled applications

On Linux ARM64, Chrome delivered one reviewed synthetic Odoo listing. The same record and receipt survived **Review later**, reopening, an explicit link to the selected goal and a second reopening. This was a browser-to-inbox transfer.

On Windows ARM64, first internship retained the title after a failed save, saved it on one retry, and retained the confirmed Project fact, its source and the original empty search after reopening. The two controlled Gmail cases and first internship used the same executable with separate profiles. The accepted and response-loss cases each used the reviewed packet and two exact attachments, with zero submissions before approval and one POST after a durable claim. The accepted case retained its original receipt. The response-loss case retained the same uncertain attempt. Checking and reopening made no extra POST.

On the ordinary Windows ARM64 build, career change retained the confirmed Employment fact and both directions across reopening. **Stop waiting** was recorded after the search outcome. A separate Linux ARM64 observation saved one result without a Stop event in the final ledger.

On a Windows ARM64 build with the same search UI and storage and a 30-second synthetic delay, the career-change journey recorded one confirmed Employment fact, two sourced directions and one authorized search. **Stop waiting** was recorded about 11 seconds after connector entry. The same run produced a single result about 30 seconds after entry. The result and Stop confirmation were visible after a normal close and reopening.

### Local model reply

On an earlier Windows ARM64 build, a real Qwen2.5 7B turn retained one exact saved vacancy at cold reopen. Its reply reported one match, but omitted the complete title and listing reference. A separate earlier local turn returned an empty native result and reached its call limit. [Earlier application source](https://github.com/Ejupi-Labs/kareero-harness/commit/6be99280de6aec0d8222719c56ac8922a868af34)

The candidate’s Linux ARM64 Qwen3 runs installed the exact app in an isolated loopback scope and seeded a synthetic listing. The first stopped during goal setup. The second bound the app window and stopped during the first goal-opening checks. Both stopped before model inference or a saved-vacancy tool result. [First guided-model run](https://github.com/Ejupi-Labs/kareero-harness/actions/runs/47242596799) · [Second guided-model run](https://github.com/Ejupi-Labs/kareero-harness/actions/runs/47246890072)

On the ordinary Windows ARM64 candidate, the reviewed guided search returned one saved vacancy with the exact title, source and observation time. The app saved the result before its single loopback inference call. Qwen2.5‑1.5B‑Instruct Q4_K_M repeated the requested field labels without their values. The native result and the original model reply were both visible after reopening with the worker stopped. The tool and recovery steps passed, and the reply’s usefulness remains unverified. [Model revision](https://huggingface.co/Qwen/Qwen2.5-1.5B-Instruct-GGUF/tree/91cad51170dc346986eccefdc2dd33a9da36ead9)

A separate Linux ARM64 observation exercised the candidate’s native service with Qwen3 4B Q4_K_M and one real local inference. The reply gave the exact match count, title, source and observation time. A second native process read the same result and reply with the worker stopped. The observation covers the service and its persisted session. [Native Qwen3 4B run](https://github.com/Ejupi-Labs/kareero-harness/actions/runs/47252025297/job/144769930067)

The seeded Linux ARM64 desktop follow-up installed the ordinary app and verified the saved goal, confirmed fact, linked synthetic vacancy and local connection in the isolated store. It bound the app window and stopped at the saved-goal visibility check before opening the goal or making a provider request. The workflow withheld the real-model phase. A normal app close was unmeasured on this run. [Seeded desktop run](https://github.com/Ejupi-Labs/kareero-harness/actions/runs/47257078620/job/144786962079)

On Ubuntu x86-64, the first WebDriver attempt was cancelled during dependency installation. A follow-up built and installed the app and stopped during WebDriver session creation. [Initial x86-64 run](https://github.com/Ejupi-Labs/kareero-harness/actions/runs/47269056760/job/144826852213) · [x86-64 follow-up](https://github.com/Ejupi-Labs/kareero-harness/actions/runs/47278290087/job/144857325381)

The final x86-64 run opened the saved goal in the installed app and completed a preflight with zero model calls. A fresh profile then ran one reviewed guided search and one Qwen3 4B Q4_K_M loopback inference. The reply gave the exact match count of one, the full title, the source and the observation time. The same result and reply were visible after a normal close and reopening with the worker stopped. The checker passed both local-model steps and the job confirmed scope removal. [Verified x86-64 desktop run](https://github.com/Ejupi-Labs/kareero-harness/actions/runs/47284799634/job/144878773419)

### macOS candidate package

The first macOS 26.7.2 ARM64 run reached the installed helper after the baseline and upgraded windows had opened normally and the draft had survived the upgrade. The helper verification failed and recovery after program damage was not reached. [First installed-package run](https://github.com/Ejupi-Labs/kareero-harness/actions/runs/47230256978)

The second run verified normal installed windows, the original draft after upgrade and rollback to the earlier bundle after deliberate program damage. The installed ARM64 helper created a synthetic Keychain entry. The verifier found its metadata and confirmed that the individual entry was absent after disconnect. The `security find-generic-password -w` read timed out. The verifier restored the original Keychain preferences. Removal of the temporary Keychain file could not be confirmed. Production API use on macOS, Developer ID signing and notarization remain unverified. [Instrumented installed-package run](https://github.com/Ejupi-Labs/kareero-harness/actions/runs/47235423389)

Safari coverage remains the unsigned Apple Silicon build of the containing app and embedded Web Extension. [Browser coverage](../README.md#verified-browser-delivery)
