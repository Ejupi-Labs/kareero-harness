# Feature Specification: Guide the first local goal

**Status**: Draft · **Created**: 2026-12-15

## User scenarios and testing

### P1 · Build and return to a goal
A new contributor follows the repository alone on a supported Linux desktop, builds from a clean checkout, creates a disposable profile and saves **Materials research in Winterthur** with the invented fact **I completed a synthetic materials analysis exercise.** and source **Practice exercise, self-reported.** After a normal close and reopen, the same goal and fact remain, with no account, mail or model configured. Independently test by following the finished guide from a clean checkout and recording the revision and environment.

### P2 · Contribute safely
A contributor finds tests, proposes behavior through a reviewed specification, and files a reproducible synthetic issue or reviewable pull request without publishing sensitive data. Test the links and render both templates; inspect their requested fields and the actual reporting channel.

## Requirements

- **FR-001**: Guide pinned Node and Rust versions, platform prerequisites, locked dependency restore, build and launch, actual source revision, and the distinction between downloads and the offline application journey. Identify first failing prerequisites and recovery.
- **FR-002**: Provide a reproducible isolated profile, UI steps and expected results for the named goal and one wholly invented fact with its source. Explain preservation of existing profiles, normal close and cold readback, and cleanup limited to test data. No optional integration is required.
- **FR-003**: Explain desktop checks, matching browser checks, revision and environment records, limitations, and the existing specification and independent review rules. Include a safe synthetic issue and change example.
- **FR-004**: Issue and pull request templates request platform, revision, safe reproduction, expected and actual behavior, tests and limits; direct people away from personal documents, addresses, tokens, private paths and sensitive reports. A private reporting link may claim availability only after the repository administrator verifies the channel without sending a report.
- **FR-005**: Preserve existing distribution, release record and asset terms; distinguish local operation, package verification and release approval. Do not change application behavior, schemas, protocol, licensing or release state.

## Success criteria

- **SC-001**: An independent contributor on the recorded Linux platform follows only candidate instructions, records actual tools, revision and elapsed times, and builds and launches successfully. Missing prerequisite and disconnected optional services have clear recovery.
- **SC-002**: Using keyboard input in a fresh profile, the contributor saves and cold-reopens the named goal and identical sourced synthetic fact; no existing data is replaced. Record observed focus and readability.
- **SC-003**: Local links and template fields pass inspection; relevant desktop checks and applicable paired checks are recorded, with untested combinations identified. Verified private reporting route is reachable without sending a report; if not verified, availability remains a release hold.
- **SC-004**: A reviewer can distinguish local use, artifact verification and release authorization, and existing terms and release guidance remain intact.

## Boundaries

The cross-repository receipt, linked listing and cold comparison are a separate coordinated acceptance. The browser-only path must remain independent. Other platforms and package support are claims only when separately evidenced. [Plan](plan.md) · [Verification](quickstart.md) · [Tasks](tasks.md) · [Checklist](checklists/requirements.md)
