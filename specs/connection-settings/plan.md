# Implementation plan

1. Commit this specification, plan and task list before application code.
2. Agree the exact UI-facing capability and operation contract with the native connection owner, including a native secure-entry boundary, provider support, Gmail scopes and cancellation/unknown outcomes.
3. Build an isolated controller and dedicated styles that follow the incumbent desktop shell. The shell injects a typed connection service and owns navigation; this branch does not modify its entry point.
4. Add focused synthetic tests for each supported action and its unavailable, pending, failure and stale-result paths. Include accessibility semantics and secret-boundary tests.
5. Check TypeScript and focused tests, inspect the rendered UI at regular and compact sizes where a safe development harness is available, then deliver the export, exact test scope and limitations to the shell owner for integration and independent review.

Unknown native capabilities remain unavailable until the native owner supplies and implements the contract. Do not implement account authentication, secret storage, browser authorization handling or provider networking in the webview.
