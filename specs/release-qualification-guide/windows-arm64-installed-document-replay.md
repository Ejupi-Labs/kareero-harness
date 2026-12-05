# Replay a Windows package for installed document acceptance

## Scope

Qualify an already-built standard Windows ARM64 package on a new hosted runner. Use the exact reviewed controller and ordinary per-user Setup. Preserve the package and run the test without a second build, provider credentials, browser access, source seeding or a nonstandard application identifier.

## Acceptance

1. The manual archive operation accepts a completed successful run of the official Windows package workflow, its exact artifact ID and outer SHA-256, and the reviewed product revision and inner ZIP SHA-256. Verify the four artifact members and the five package members, the two manifests and the three PE ARM64 digests before taking any installation action.
2. Require the ephemeral Windows ARM64 runner and unused normal Known Folders. Invoke Setup without a root override. Compare the installed entry, versioned payload paths and launcher versus payload hashes. A bounded installation that cannot be observed stops before the controller.
3. Invoke the approved controller with the installed root, release manifest, product revision, Setup hash, disposable account SID and a fresh evidence directory. Keep the SID and setup diagnostics out of evidence. Observe the actual child token and foreground. The controller's offline cases use two scratch originals and read-only cold byte verification. The standard-user assertion remains distinct from hosted UI results.
4. Preserve a bounded, synthetic controller receipt even if the native UI proves incomplete. Use the ordinary runner disposal. Upload only the package/Setup receipt and the controller's sanitized observation, with no profile, raw logs, credentials or scratch originals.
5. The ordinary package and PR workflow lanes use their previous inputs. Verify this replay locally without installing anything, using the existing archived historical package for byte checks and the exact controller's unit tests and PowerShell parser.

## Implementation order

Bring over the approved controller's fixture, tests and updated installed acceptance contract. Add the separate archive selector and bounded handoff using the existing carrier. Verify the carrier diff and compare the fixture files with their source pin before review.

