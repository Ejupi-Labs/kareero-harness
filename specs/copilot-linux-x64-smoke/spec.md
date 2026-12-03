# Copilot Linux x86-64 signed-out verification

## Behavior

Independently verify the official, pinned Copilot runtime on a native Linux x86-64 runner before proposing support for that platform. The check must exercise the provider SDK's real owned-process options and authentication guard, with no account, token, model session, or network access during execution.

## Acceptance criteria

- The native source commit, official archive, extracted executable, runtime version, and protocol version are identified and checked exactly.
- The runtime starts with a new empty home, reports signed-out status, and the same provider guard refuses it before any model session.
- After applying only the proposed Linux x86-64 platform-gate change in the temporary source copy, the real public verification entry checks the same pinned executable and refuses the signed-out profile.
- The owned process terminates; no binary, credential, or local evidence is uploaded. A signed-out pass does not establish entitlement, billing, or authenticated operation.
- The check remains separate from the application integration branch. It does not enable a platform; any support change requires a separately reviewed delta after a successful check.

## Plan

1. Check out the verification branch and the exact native source commit in separate directories; obtain the official versioned release and check both hashes.
2. Apply the single proposed platform-gate change and append a test module only in the temporary native source copy; compile locked dependencies, then run that test with a clean environment and an isolated network namespace.
3. Record only the CI result and bounded facts; retain no uploaded artifacts or provider output. On failure report the measured boundary without enabling support.
