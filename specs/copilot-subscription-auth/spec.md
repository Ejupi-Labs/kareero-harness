# Copilot subscription authentication

## Outcome

A person can connect a supported, user-authenticated GitHub Copilot subscription through a documented official authentication route. Model discovery and generation must each verify the authenticated user-owned channel with the pinned official runtime. The connection does not pin the GitHub account: an active account changed in GitHub CLI may be used on a later request. Opening Settings or checking models does not submit a model request. A configured connection is not proof of entitlement, billing, or a successful turn.

The current SDK's empty mode uses an isolated runtime directory and disables its system-keychain integration. Consequently the ordinary Copilot CLI login cannot be assumed visible to Kareero. The official SDK also documents GitHub CLI authentication as a distinct fallback. Establish which route is effective before describing it as usable. Do not copy, expose, or retrieve the user's OAuth token in Kareero.

## Acceptance

- On the supported Windows ARM64, Linux ARM64 and Linux x86-64 combinations, discovery and generation each verify the documented user-owned authentication route. If the route is unavailable, unauthenticated, ambiguous, or returns an unexpected host or authentication type, refuse before model discovery or a turn as appropriate. Explain that changing the active GitHub CLI account changes the account a later request may use.
- Admit only the runtime's `gh-cli` authentication for `github.com`; reject `user`, environment-based and unknown authentication types before catalog access or session creation. Recheck on each model call, including each round of a multi-round turn. The active account can change between calls, so documentation must not imply an account was pinned.
- Preserve the official executable hash, version and protocol checks, empty mode, private runtime and working directories, environment token and alternate-provider exclusions, bounded model output, and absence of registered OS, filesystem, MCP or other ambient tools. A renderer cannot supply credentials, executable paths, authentication headers or provider endpoints.
- Construct the child environment from an explicit set of operating-system and user-session variables needed for the official runtime and GitHub CLI, rather than inheriting arbitrary Copilot provider, override, hook or token settings. Put runtime cache and temporary files under its private directory. Keep the GitHub CLI's selected configuration and platform credential-service session available without inspecting their contents. Missing prerequisites fail closed.
- The selected login must survive the distinct short-lived runtime instances used for discovery and generation without transferring credentials through Settings, command-line arguments, logs, or new plaintext credential files. Retain the SDK's system-keychain isolation and never inspect a personal credential store during tests.
- A controlled synthetic identity and transport demonstrate discovery and a model turn across separate runtime instances, including signed-out and unexpected-authentication negatives. Where possible exercise the pinned official CLI without network or a real account and demonstrate the exact supported credential channel; distinguish a simulated peer from that measurement. No external model request, personal token or paid inference is permitted.
- Document the precise prerequisites and steps for each supported route, the separation of disconnect and provider revocation, and what has and has not been measured. Normal build and test gates run on the reviewable candidate, followed by independent review.

## Plan

1. Inspect the pinned SDK and official CLI documentation, and characterize the official runtime in an isolated synthetic environment without real credentials.
2. Select the smallest supported authentication route that satisfies the acceptance criteria. Record any limits that cannot be measured rather than enabling a speculative route.
3. Implement and test the connection and documentation together; review the final diff, run applicable checks, and submit a separate draft pull request.

## References

- [Copilot SDK authentication](https://docs.github.com/en/copilot/how-tos/copilot-sdk/auth/authenticate)
- [Copilot CLI authentication](https://docs.github.com/en/copilot/how-tos/copilot-cli/set-up-copilot-cli/authenticate-copilot-cli)
- The locked `copilot-sdk` 2.0.7 describes `gh-cli` as authentication delegated to GitHub CLI in its generated `AuthInfoType` and lists it as a possible `GetAuthStatusResponse.auth_type`. This is a protocol contract, not an observation of an authenticated account.
