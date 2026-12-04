# Portal credential inventory and Unix terminal

Extend the [portal credential specification](../spec.md) and its [native ABI](portal-credentials-v1.md) without changing the existing origin, tenant, account, revision or authority rules.

## Inventory

The local catalog has no application limit on the total number of entries. Manual creation keeps exact per-identity uniqueness. A platform credential-store failure still surfaces through the existing local status. When integrating the separately delivered registration broker, apply the same ceiling removal to authorized staging and retain its per-identity and attempt-ledger checks.

Use the existing inventory command with an optional `{search, cursor, pageSize}` request. It returns the existing capability flags, one page of metadata and a nullable `nextCursor`. Omitted input returns the first page. Default page size is 24 and maximum is 50. Search is a bounded literal case-insensitive substring match on canonical origin, tenant or account. It does not change exact credential identity. Order by canonical origin, then tenant and account using the catalog's stable ordering. A cursor resumes after the prior page tuple under the same search and remains usable if the prior row was removed. It grants no authority. The catalog query fetches at most one extra row to establish whether another page exists. Opening or searching inventory does not access the OS store or the portal.

Settings offers search, next and previous pages. Changing search starts at the first page. Refresh and ordinary entry mutations keep the page bounded. Announce loading and empty search results, retain exact account context, and discard late results from an unmounted Settings page.

## Installed Unix CLI

On Linux and macOS, use the packaged `kareero-cli portal-passwords` entry. Supported commands are `list`, `add`, `replace`, `check`, `disable`, `enable` and `remove`. The process resolves the same local app profile as the desktop. It accepts only the command name in argv. Identity, search, page navigation and exact account selection occur in the controlling terminal. Choose an entry from the same paginated catalog and use its current revision. Removal requires an explicit confirmation of the displayed account.

Reuse protected terminal input with echo disabled for add and replace. Require an interactive terminal and report unsupported or unavailable input without accepting a redirected password. Keep password material in zeroizing native memory and use the real isolated service of the platform keychain. Existing native checks and cleanup control the result of add, replace and remove. Terminal commands manage only local entries. The browser continues to require a separately reviewed person choice or a valid delegated registration mandate.

## Verification

1. Reopen a catalog of more than 128 synthetic identities, page through each exactly once and add a further identity. Check bounded pages, final cursor absence, case-insensitive search, malformed and cross-search cursors, and continuation after removal of a cursor anchor. Repeat the ceiling regression for delegated staging when the registration broker is integrated.
2. Exercise search and page navigation through Settings with compact and keyboard-usable controls. Verify empty and stale states, and that mutation refresh respects the query and page size.
3. Use the installed Unix CLI in an isolated app profile and real OS keychain service. Verify hidden input and normal add, check, replace, disable, enable and remove. Confirm absence of the exact old and deleted slots. Test rejection of redirected input, stale selection and removal cancellation. Report Linux and macOS separately and distinguish portable source checks from measured installed behavior.
4. Once the installed browser has the credential adapter and page consumer, verify one person-directed sign-in on the first qualified paired browser. The CLI entry and inventory changes confer no native browser capability.

Run the [Unix PTY verifier](../../../tests/portal-credentials/qualified_unix_terminal.py) from a checkout with the frontend built and with an external Cargo target directory. It builds the normal CLI with a fresh qualification identifier, checks terminal echo before sending each canary, and uses the platform's actual OS store.

On macOS, validate the exact source pin in a disposable local user session. Set a temporary file Keychain as the only user search entry and default while running the PTY exercise. Capture the original user settings first, then restore and verify both before deleting only the temporary Keychain with the original file identity. Keep both generated portal canaries and the temporary Keychain password out of process arguments, files and reports. Report the CLI lifecycle and custody cleanup separately. The [macOS runbook](../../../tests/portal-credentials/macos-keychain.md) describes the receipt and distinguishes a qualifying source build from installed-package evidence.
