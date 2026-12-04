# Verify the installed macOS desktop

**Status:** implementation specification
**Scope:** disposable hosted Apple Silicon verification; no desktop product or Safari changes.

## Installed secure-entry helper

On an isolated hosted Apple Silicon user, qualify the exact later archive's installed, ad-hoc-signed helper as a separate observation during the existing install, upgrade and rollback sequence. With a new disposable default Keychain and new private catalog, the installed helper accepts a synthetic credential through a no-echo terminal, stores it, and disconnects the same connection. An independent Keychain read must match before disconnect and be absent afterward; catalog and terminal bytes must not contain the credential. On every exit attempt to restore the prior Keychain default and search list; require verified restoration before success or removal of the positively owned disposable Keychain. An unverified restoration fails the run and retains the Keychain for runner reclamation.

Use the previously verified packager for the historical baseline, which predates the helper, and the later product's own packager for the candidate. Verify each exact source revision and archive receipt. Report helper and Keychain evidence separately from bundle adoption and rollback. Do not claim Developer ID signing or notarization from an ad-hoc signature.

## Secure-entry diagnostic after an incomplete run

The installed helper verifier must identify its first unsuccessful functional phase using a closed set of phase and result names. Its diagnostic must not print native output, credentials, connection identifiers, account names, arguments, or paths. It must preserve the existing no-echo, exact vault readback, disconnect, and secret-absence checks; a diagnostic is not evidence that a later phase passed. A failure during cleanup must be reported independently without replacing the original functional failure. Unexpected exceptions, timeouts, malformed child output and abnormal exits receive fixed classifications without exception text.

Keychain file identity is an ownership guard, not a promise that macOS will preserve an inode across a legitimate write. Do not assume the observed replacement was legitimate, nor delete a changed, missing, symbolic-link or otherwise unverified file. Restore and positively verify the prior default and search list before attempting owned cleanup. If identity cannot be proved, retain the isolated Keychain for runner reclamation and report that cleanup was withheld. Do not claim rollback when the earlier functional failure prevented its execution.

Verify the diagnostic with synthetic seams covering each fixed functional phase, malformed and failed child responses, a simultaneous exercise and cleanup failure, successful restoration, unchanged owned identity, and changed or unknown identity. Assert that public diagnostics contain only allowlisted phase/result values and no supplied sensitive strings. No new hosted execution follows from this source change; a separately reviewed candidate and authorized disposable runner are required.

When secure-entry fails, independently attempt the existing application rollback only after positive restoration of the previous Keychain default and search list. An identity or deletion failure after that positive restoration retains the Keychain but does not prevent the separate application rollback. Report rollback as `PASS`, `INCOMPLETE`, or `NOT_ATTEMPTED`, without converting the secure-entry failure into success. An unverified restoration, unknown setup, or other ambiguous security context withholds rollback. Test both independent completion and refusal without a live runner.

The diagnostic verifier may come from a separately reviewed verification commit while the application still builds from the named candidate. The workflow must bind and report both source identities, and execute the reviewed verifier rather than the older verifier in the candidate checkout. No product file or package is changed by the diagnostic source.

## User scenarios and testing

### Install and open a named candidate (P1)

Given a clean standard-user Apple Silicon runner and a bundle built from an exact product commit, install the app bundle into the runner user's Applications directory, open the exact installed app, observe its owned window and normally quit the same process generation. Package digest, architecture and app identity must match the builder's receipt. A successful build alone is not an installed-window result.

### Replace and restore a bundle (P2)

Given an independently identified earlier bundle and a later candidate, create one synthetic local draft through the installed CLI, replace the earlier bundle with the candidate, and verify that the exact original draft and on-disk database identity persist. Observe and normally close the candidate's installed window. Damage only the disposable candidate bundle, restore the original bundle, verify its signature and confirm the same draft and window can still be opened.

The first qualification compares the previously verified `5d12b0439c704991ef7956d3885c5d006e4016b6` test product with public main `1b06804484e7780fda3b1eec87959176db0f46c7`. The former is a historical test source and is not an ancestor of the squashed public main. The observation establishes the named bundle replacement and persistence; it does not establish an upgrade from a published store release. A future release qualification must name its own earlier release and final candidate.

The first hosted attempt obtained no runner and produced no product observation.
The next single comparison targets the exact reviewed integrated desktop candidate
including connection settings, its shell and native runtime. Keep the separately
named earlier synthetic baseline and bind the final candidate commit before any
run. A supported standard Apple Silicon runner such as `macos-26` is permitted;
check its actual architecture, console, OS version and duration. No result from
the earlier attempted candidate is inferred.

## Requirements

- Reuse the previously qualified installed-window ownership checks, stronger process-generation binding, package verifier and synthetic tests. A missing owned window, ambiguous process, unexpected directory, altered package, stale bundle or failed cleanup withholds the relevant result.
- Run only in a fresh non-root GitHub-hosted arm64 macOS user with the normal console bound to that user. Refuse existing app or data paths. Do not copy real user data, change product code, test Safari, publish a package, or upload local/private evidence.
- Pin the exact product revisions, builder receipt, archive digest and runtime identity in the result. Preserve the distinction between historical candidate, current public candidate, and final integrated release candidate.
- Report first open, replacement, data continuity, candidate open, restored open and cleanup separately when possible. A partial failure is not a pass. Existing runner logs are execution evidence; no new artifact publication is required.
- Describe the result as locally ad hoc signed and not notarized. Do not claim Developer ID, notarization, a signed installer, Gatekeeper approval or Safari runtime compatibility.

## Acceptance

The existing pure verifier tests pass. The sole hosted run's sanitized result identifies macOS/arm64, exact source and package digests, three bound window/normal-close observations, the retained synthetic draft, the damaged-bundle restoration and the ownership-scoped handback. An unavailable hosted console or failed guard remains an explicit unverified result. Independent QA decides whether evidence applies to a release candidate.
