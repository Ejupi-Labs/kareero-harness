# Historical desktop replays

The historical desktop workflow must run only on a manual selection. One selection starts one bounded job on its original supported platform and identifies the archived product revisions it measures. The current workflow and verifier checkout remain attributable independently of the older installed or built product. Existing release, push and pull request workflows keep their behavior.

The Linux selections cover the native local model, the guided desktop, its seeded variant and the WebDriver journey. A seeded or WebDriver run must validate the pinned native observation before inference. The macOS selections cover the two recorded install and recovery pairs, including temporary Keychain custody on the integrated pair. Fixed package and model inputs, locked builds, ordinary installer entry points, evidence checks and cleanup stay in effect. A missing historical input leaves its check incomplete.

The Linux and Windows package recovery checks use the archived, adjacent releases on their original platform. Each run observes the installer and the synthetic draft after rollback. Their driver source remains available from the release branch after historical development branches are removed. A separate offline selection checks startup image sampling and the older browser inbox popup projection with synthetic observations.

The Linux signed-out Copilot check must be manually selectable on the requested revision. It retains its two checkout identity checks and official runtime digest. The tag `archive/desktop-verification-598da66` retains the historical source and its parent baseline used by the ordinary Windows and Linux desktop checks.

Preserve other reviewed historical desktop fixtures at their public revisions. For diagnostics whose timing, exact branch history or runner ownership form part of the measurement, identify the immutable source and distinguish archived evidence from a current qualification. Retain the current product implementation and newer Windows acceptance controllers.

Verify the manual choices and job conditions, the exact source and tree bindings, and representative offline tests. A local comparison of the public branch graph or a workflow syntax check does not constitute a hosted replay.

## Running a check

In Actions, select **Historical desktop replays**, choose a revision containing the workflow and select one check. For the signed-out runtime, select **Copilot Linux x86-64 signed-out verification** and choose the revision to test.

| Selection | Source and measurement |
| --- | --- |
| `native-arm64`, `guided-arm64`, `seeded-arm64`, `webdriver-x64` | Qwen at product `6d5ab9f8`, tree `7db0d8b3`, with the model and runtime digests recorded in the driver. Seeded and WebDriver runs validate the archived native observation from [run 47252025297](https://github.com/Ejupi-Labs/kareero-harness/actions/runs/47252025297/job/144769930067). The durable JSON contains identifiers, digests and outcomes. |
| `macos-installed` | Install, upgrade and recover from `5d12b043` to `1b068044` on macOS 15, using the verifier at `90ee5dbd`. |
| `macos-keychain` | Install from `5d12b043` to `6d5ab9f8` on macOS 26 with the earlier packager at `af775fe7`. Check the Keychain helper digest and temporary Keychain recovery. |
| `linux-recovery-x64`, `linux-recovery-arm64`, `windows-installed-data` | Install and upgrade the `5d12b043` / `d89209ad` pair, then roll back and reopen a synthetic draft. The annotated tag `archive/desktop-upgrade-verification-d89209a` retains both product commits. |
| `offline-observations` | Exercise pure startup image classification, the historical inbox's published popup receipt and a goal switch against a temporary SQLite database. |

The original Qwen and macOS verifier revisions are in this branch's Git history at `0436da32`, `90ee5dbd` and `a062bd5b`. Earlier experiments in display timing, calibration, assessment, search and browser process diagnostics also depended on their original runner environment. The inventory and backup identify those earlier experiments by commit. Current candidate qualification uses the current release checks.

The offline startup check must also validate the order of native window observations. Cover both a directly mapped client and a window-manager frame that reparents the client. A visible first frame requires a complete event history and the same observed window and geometry at both ends of a sample. Synthetic records exercise the validation logic. A measurement of the installed desktop requires the live observer on its platform.

The Windows verifier's session contract has a separate synthetic test. A failed start must distinguish a proven absence of launch, a fully closed launch and an unknown owner. Uncertain ownership withholds subsequent starts. A session must retain the same foreground process and window handle through its observation, bind the expected executable and return both root exit and absence of owned processes on close. A simulated session can test these decisions. The installed Windows process-close test separately measures a bound normal close.
Run the Windows session contract with Node's test runner in its manual job. The ordinary renderer suite must complete independently with Vitest.
