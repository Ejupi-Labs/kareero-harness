# ARM64 native guided model qualification

## Scope

Measure one guided saved-vacancy turn from the production Rust service in candidate `6d5ab9f82c295ea286f0691b6e0643a9821450a4`, tree `7db0d8b32de56055cad2be3d64076e479e0d7b29`. Use the same official Qwen3 4B model, CPU runner, artifact digests, licenses, inference settings and reply oracle as the [desktop qualification](../linux-guided-model-qualification/spec.md). This observation covers the native service and its persisted result. The desktop qualification continues independently.

Use a separate, first-attempt purpose branch on `ubuntu-26.04-arm`. Build a verification-only executable from the reviewed candidate with a temporary entry point that delegates to the same `goal_agent::turns::run` and `Connections` as `run_goal_agent_turn`. Check the candidate tree before staging the entry point. Pin the temporary source and executable in the receipt. The source change adds only the measurement entry point, with no test-mode build, alternate adapter or changes to the production service. Keep the executable and profile within the runner.

## Procedure

1. Through the native store APIs, prepare a fresh profile with one synthetic goal and one linked synthetic inbox vacancy. Bind the listing to its committed inbox receipt, operation and payload digest. Save the pinned loopback connection with the production provider catalog. The profile has no mail account or application records.
2. Stage dependencies and artifacts, then start the native driver, observation relay and official worker in one owned, offline, ordinary-user network namespace. Verify IPv4 loopback, absence of other listeners or routes, and settled worker and namespace ownership. Check architecture, digest, license and resource preconditions before inference.
3. Admit one reviewed guided request with both optional context flags false. Use the real saved-search tool, connection generation, model adapter and SQLite session. On one actual POST, verify that the persisted running turn already has the same exact native result and that the request conforms to the complete configured local-provider envelope. Forward the body unchanged to the real model. Compare its reply with the stored reply and assess the same four-field oracle.
4. Stop the worker and relay, verify that their sockets and processes are gone, and run a second native process that only reads the same store. Require the exact persisted session revision, result and reply, and no new turn or inference. Report native tool, reply and cold-read outcomes separately. Do not feed this evidence to the release matrix's desktop steps.

## Acceptance

- Exercise the real compiled driver beforehand with a controlled loopback transport in a fresh profile. Verify unchanged POST, preserved tool result and exact second read. Label this case as a transport control.
- Review the carrier and exact staged-source change independently before selecting the one hosted attempt. Keep the two previous GUI attempts and their evidence separate.
- Print only closed phase outcomes and synthetic digests bound to the candidate, executable, model, runtime, request, result and reply where observed. Do not publish raw records, profile, model replies or executable artifacts.
