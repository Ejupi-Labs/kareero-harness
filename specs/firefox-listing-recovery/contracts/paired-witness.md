# Paired Firefox witness boundaries

## Browser and native host

The existing [paired Firefox manifest](https://github.com/Ejupi-Labs/kareero-browser-extension/blob/e778cfeacf513788a2226c3affb77c18e9811363/src/manifest.firefox-paired.json)
identifies `listing-inbox@kareero.org`. The browser must discover the current scoped
`com.ejupilabs.kareero.listing` manifest and start the exact installed host. Use the existing
[managed registration](../../../tools/pair_listing_browser.py) and
[Mozilla launch checks](../../../src-tauri/crates/listing-inbox/src/mozilla_registration.rs).
Record the actual Firefox grant, real toolbar entry and trusted input. The toolbar action
supplies the transfer. Keep the fixture, Firefox, app data and all desktop processes in one
continuous ordinary-user runner for each case. Use separate disposable cases for stock success,
permission denial, a granted stale capture and uncertain recovery.

The existing [delivery protocol](https://github.com/Ejupi-Labs/kareero-browser-extension/blob/e778cfeacf513788a2226c3affb77c18e9811363/src/listing-delivery-protocol.mjs)
uses `SUBMIT` and `STATUS`. A successful commit binds operation, committed exchange, receipt
and payload digest. A later STATUS for the same operation and digest has its own exchange
identity. It can add metadata while reporting the original receipt and the current slot separately.
Use the [native exchange ledger](../../../src-tauri/crates/listing-inbox/src/store.rs) for custody
readback. Count trusted UI activations, Firefox native-bound frame attempts by kind, receiver
launches, distinct admitted exchanges, committed operations and durable listings independently.
An identical replay can reuse an admitted exchange. Record all occurrences in the attempted
message count, even when the exchange ID repeats.

### Ordinary-user observation

After separate execution authorization, preflight an existing, read-only process and pipe
observer scoped to the owned synthetic pair in the same disposable runner. It must work at the
ordinary UID with the normal Firefox launch path and sandbox. Process and pipe tracing is
eligible only if the existing runner permissions allow it, it can establish coverage, and stock
behavior is preserved. Record the observer identity, method, any effect on the run and its
coverage limits. Use the actual Firefox, XPI, manifest and packaged receiver, with ordinary
permission and registration. The stock case excludes a shim, launch wrapper around the receiver,
registration redirection, new instrumentation and sandbox or security-setting changes.

Start observation with the Firefox process tree and before setup actions that could trigger
delivery. For each case record the interval covering the relevant pairing, popup, Read, consent,
document changes, Send or Check actions through terminal state and known browser and receiver
settlement. Follow the subprocess that actually requests the host launch. Bind a successful
launch to the Firefox lineage, the mapped UID, verified executable identity and the manifest path
and add-on ID arguments. Track failed launches separately. Observe the Firefox write side of
the bound native-message pipe and correlate it with the receiver input. Reassemble lengths and
messages using the [existing one-frame native contract](../../../src-tauri/crates/listing-inbox/src/host.rs).
Record only the direction, version, kind, operation ID, exchange ID, payload digest and failure
or partial-frame disposition needed to identify each occurrence. Compare that tuple with the
trusted control interval and read-only ledger. Keep private values and any temporary observation
data within the runner.

An attempted frame is a complete or failed frame write that the observer can classify at the
Firefox native-message boundary, including every repeated frame. An API request that fails
before a pipe opens is a different observation. Record it separately when observable. A
receiver-side read alone establishes delivery of a frame. A visual status or timeout alone
cannot establish that asynchronous work settled. If a browser path such as a portal prevents
binding the launch, a write cannot be classified, an unobserved callback could still run, or
ordinary-user observation is unavailable, mark the affected discovery, count or zero claim
incomplete and state the last observed stage. Use the same rule for pre-pipe failures when
claiming a zero native dispatch. Preserve independently supported UI and custody results.

For the granted stale-capture control, bind one trusted original Send to the explicit
stale-preview refusal when the control stays reachable with all grants intact. The refusal
may carry the prior operation identity. Use the covered native interval for the zero SUBMIT
claim. If invalidation or popup closure prevents activation, record the actual UI boundary
and leave dispatch-time refusal unobserved.

## Desktop evidence and receipt reuse

Use `save-goal`, `browser-send`, `defer-cold` and `link-cold` from the existing
[release runbook](../../../tests/release-qualification/runbook.md#run-the-journeys) and
[checker](../../../tests/release-qualification/check.py). Keep the same Harness archive and
app-data identity across four distinct desktop lifetimes. The first records the title-only
save, blank aim and normal pre-transfer quit. The second covers Send and review. Two normal
post-send restarts then verify the deferred item and the durable link in that order. Keep one
Firefox session and the same original browser observation from Send through both restarts.

Bind `browser-send` as `paired-browser` with the verified XPI digest. The other three use
`desktop` and a null companion digest. Use the same chosen goal ID in `save-goal` and
`link-cold`, and the same receipt and observation digest in all three browser custody steps.
Match the matrix `assembly.revision` and `assembly.tree` to the clean measured runtime checkout
in the [plan](../plan.md#technical-context). Pass that checkout to `check.py --checkout`.
Each receipt requires its witnessed facts. An unobserved blank aim or pre-transfer normal
quit leaves `save-goal` incomplete. The checker validates receipt structure, hashes and
continuity. Keep launch and attempt coverage, keyboard and status observations, goal isolation,
manual identity and cleanup in the supplemental [witness records](../data-model.md).
Check each scoped receipt alongside the supplemental observation dispositions. Review the
evidence for each inapplicable field and identify each applicable fact that remains
unobserved. Keep the existing receipt status and fact schema. An inapplicable supplemental
field supplies no measured value for a required receipt fact. A missing required fact leaves
the affected receipt incomplete. Review each supported receipt separately from the result for
the full assembly matrix.

The saved-search summary carries `browser:<receipt>:<operation>:<digest>` and a separate
`manual:<listing-id>` in the chosen goal. Compare the original URL in retained evidence. The
existing [saved-search checks](../../goal-agent-session/quickstart.md#installed-desktop-check)
cover detail semantics and normal desktop focus. In this witness the Browser item originates
from the real toolbar and the manual item originates from the ordinary Harness save and link.
Record an exact prior supported selection when available and recover it from the same
saved-goal session after normal reopen. Compare it and any existing assessment, packet and
delivery state before and after the manual inspection and Back.

## Fault evidence

Ordinary receipt readback and an installed post-commit uncertain-reply witness have distinct
preconditions. An installed loss claim requires the actual receiver commit while the original
operation remains visibly unconfirmed before Check. Keep the original operation and receipt
through the readback and bind the actual Check interval to a STATUS attempt, its distinct
exchange and zero additional SUBMIT attempts with the observation above. Record focus and
status reachability after Send and Check settle. If the stock run cannot establish the required
conditions, mark the affected criterion incomplete. The existing broker timeout test provides
separately attributed diagnostic coverage. Any new deterministic diagnostic requires its own
approved test-only scope, artifact and method record.

## Installed file identity

The directories which lead to an installed file may be writable by a group only under [A folder only I can change](../../career-campaign-documents/contracts/save-a-word-copy-for-the-employer-website.md#a-folder-only-i-can-change). The registration tool, the Mozilla launch checks and the current-user installer apply that rule. A shared directory is refused; the tool names it. For a directory which my account owns it gives the command which stops sharing it. For any other it says that an administrator has to change it or that a place which is not below it works. Kareero's own data directory must still be writable by its owner alone, which Kareero restores when it starts.

This applies to every browser the [managed registration](../../../tools/pair_listing_browser.py) pairs on Linux. The installation record keeps, for the host executable, the pairing file and the manifest, the device, inode and SHA-256 written when Kareero put the file there: at pairing, or for the receiver at its last renewal. A restart can change the device number of an unchanged file, so both the registration tool and the [Mozilla launch checks](../../../src-tauri/crates/listing-inbox/src/mozilla_registration.rs) ignore the recorded device and inode. A file is the installed one when its exact path, owner, mode and SHA-256 match, under the existing ancestor, link and size checks. The record format is unchanged.

So a file replaced by identical bytes with the same owner and mode at the same path counts as the installed file, and unpairing removes it. A link, another path, owner, mode or content stays refused and is left untouched.

Acceptance: after only the recorded device numbers change, delivery, unpairing and pairing again work. Changed content, mode or a linked file stays refused. Verify with the listing host's registration tests and `tests/browser-pairing`, which also cover a private folder below a shared one, Kareero's own data directory while a private group can write to it, and the refusal of a directory owned by the system.

## On Linux, the receiver follows the active release

The receiver is the program `kareero-listing-host`, which passes a listing from the browser to Kareero. Pairing puts a copy of it in Kareero's data folder and records the SHA-256 of that copy in the installation record. This section applies to the Linux pairing of [every supported browser](../../../tools/pair_listing_browser.py). Windows and macOS have no such pairing.

### The rule

After `install` and after `rollback`, the [current-user installer](../../../tools/distribution/linux_install.py) gives a paired browser the receiver of the active release. A rollback renews too: the paired receiver is always the one of the active release. The installer which runs does the work, with the receiver of the release which is now active, so a rollback to a release made before this rule renews as well. Once the manager of such an earlier release is the active one, its own `rollback` renews nothing.

Only two files change: the copy of the receiver and the installation record, which gets a new identifier and the identity of the new copy. The browser's registration, the pairing file, the admitted extension and the saved listings stay as they are. Nothing is written or created when no browser is paired, or when the copy is there and its recorded SHA-256 is that of the release.

A pairing which already has the release's receiver, with the other two files as recorded and as pairing would write them now, is left as it is without a word. This holds also while Kareero holds its data folder, and for Chrome, Chromium and Edge when the folder of the registration or of the copy is linked or shared: they keep working. The data folder is different, as every receiver refuses it; the next paragraphs say what is then said.

The receiver of every browser refuses to start when the data folder is itself a link, belongs to another account, or can be written by a group, also a group of the person's own, or by others. The Firefox receiver also refuses to start when a folder which leads to the record, the copy, the pairing file or the registration is linked or shared; Chrome, Chromium and Edge hear nothing about those other folders. `install`, `rollback` and `status` then give the reason although the copy is right, also after a renewal which just changed the copy, and change no folder: "Chrome cannot send listings to Kareero: its receiver, the program which passes your listings to Kareero, refuses a folder of the pairing. The pairing is kept, and Kareero itself is ready to use.", with the browser's name, followed by "Reason:" and the folder with what to do about it. A data folder which is a link is also refused by Kareero itself, so the last sentence is then only "The pairing is kept." When no other account but those of a group can write to the data folder, which for Firefox has to be a group of the person's own, the reason is "Kareero's own folder", its path, "can be changed by a group. Open Kareero once, which makes the folder private again." Pairing again is not needed and is not advised.

The installation counts whatever happens to the pairing. The exit code and the JSON on standard output are those of the installation. Words about the pairing go to standard error. When standard error is closed or cannot be written, those words are lost and nothing else changes; `status` says them again.

### Refused before any file changes

- Kareero holds its data folder for longer than two seconds.
- The installation record cannot be read or is damaged. The reason says so in words and names the record, or names what is wrong in it. A link where a file belongs is said in words with the path. So is a registration path which no file can have, also because it is too long as a whole with the name of a hidden file beside it; one which is not a full path without `..`; and one which is not written in its plain form, because it has an empty part or a part which is only a dot. The one such path which is accepted is the one which pairing would write under the present settings. Its identifier, browser, extension and registration path must be text, and the path must end as the registration of that browser does. The registration tool refuses such a record in `pair` and `unpair` too.
- The data folder, the folder of the copy or the folder of the registration is shared, or is reached through a link. The reason names the link and says to put the real folder there. The registration tool gives the same reason in `pair` and `unpair`.
- The release's receiver is not a trusted program for this computer.
- The registration or the pairing file is missing, or one of the three recorded files was changed. Only the copy may be missing.
- The pairing file or the registration is not what pairing would write now for this release and this data folder. A data folder which was copied elsewhere is one such case: the browser still starts the copy at the old path.

The registration path comes from the installation record, so an update needs no setting which the pairing was made with.

### Order of the renewal

The record never names a file which has other bytes. Hidden files which an interrupted pairing left under the old identifier are removed first. Then:

1. Write the new receiver and the new record beside their places. If this fails, remove both. The old pairing is whole.
2. Remove the old copy and flush its folder. This flush comes before step 3, so that a power cut cannot keep the old copy beside the new record.
3. Replace the record in one rename and flush.
4. Link the new receiver into place, remove its second name and flush.

| Stopped | What is left | Ways out |
| --- | --- | --- |
| Before step 2 | The old receiver, which works | `install` again, or `unpair` and `pair` |
| From step 2 until step 4 has linked the copy | No receiver: the browser gets no answer and nothing reaches Kareero | `install` again, or `unpair` and `pair`. After step 3, `pair` alone also works |
| After step 4 has linked the copy | The new receiver, which works | Nothing to do |

The `unpair` of every release, also of releases made before this rule, removes what a stop leaves, except hidden files which were still being prepared.

### What the person reads

After a renewal, with the browser's name: "Kareero kept the Chrome pairing. Its receiver, the program which passes your listings to Kareero, is now the one of this release."

When the renewal cannot be done:

> Chrome does not use this release of Kareero yet. Until you pair it again, sending a listing can fail or show faults of another release. Kareero itself is ready to use.
> Reason: *why*
> If a file was changed, move it to another folder first. Then pair Chrome again:
> *the `unpair` command and the `pair` command, with the recorded extension*

The commands use full paths. The `pair` command carries `--not-sandboxed` when `pair` would otherwise refuse the browser as one installed in a sandbox (see below) and the manager which runs the command knows the option. They carry `XDG_DATA_HOME` if it is set. For Chrome, Chromium and Edge they carry `CHROME_CONFIG_HOME` with the recorded configuration folder, unless that folder is `~/.config` and neither `CHROME_CONFIG_HOME` nor `XDG_CONFIG_HOME` is set.

When the commands cannot reach the recorded registration, the recorded registration of Chrome, Chromium or Edge is outside the present home folder and its configuration folder is not `CHROME_CONFIG_HOME` (the commands would pair the browser of that other home), or the record cannot be read, the last part is instead: "To pair it again, move these files to another folder. Then use the pair command in INSTALL.txt:" followed by those of the record, the pairing file, the copy and the registration at the browser's usual place under the present settings which exist. A recorded registration at another place is not listed and is left as it is: it still names the copy, so the browser works again once the copy is back. A later `pair` which meets such a file names it and asks for it to be moved to another folder. With an unreadable record the name is "Your browser", and the registrations of all four browsers at their usual places are listed.

A folder reached through a link stops the printed commands too, until the real folder is there again. The warning or the refused command names the link and says to put the real folder there, and nothing else: another path to the same folder is refused for a browser which is already paired.

`status` writes nothing. It reads the record and the three files and says nothing about the pairing's files when the pairing has the receiver of the active release and the other two files are as recorded, except for the refused folders above. It can still speak about the package of the paired browser (see below). Otherwise it shows the same words, with the reason for what it found: a missing or changed file, a registration which does not fit, a linked folder, or "The pairing has the receiver of another release."

A folder which is refused because it is shared is named with the `chmod` command which stops sharing it, without advice to run the last command again: after a rollback that would select the other release.

### Acceptance

- Update and rollback give a paired Chrome and a paired Firefox the receiver of the active release, and the listing sent before is still confirmed.
- Each refusal above leaves every file as it was, the installation ends with exit code 0 and the usual JSON, and the printed commands, or moving the listed files away and pairing, lead to a working pair once what the reason names is repaired.
- The exit code and standard output are the same when standard error is closed, full or no longer read.
- A stop before each file operation of the renewal, also two stops in a row, is healed by `unpair` and by a further renewal.
- `status` warns after a renewal which could not be done, also when the copy is missing, writes nothing, and is silent when the pairing is right and no browser package is to be named, or no browser is paired.
- With a right copy behind a linked or shared folder of the registration, `install` and `status` give the reason for Firefox and say nothing for Chrome. For Firefox the same holds for the folder of the copy. A data folder which is a link or which a group or others can write to is named for every browser.
- A renewal by `install` or `rollback` which changes the copy still names a folder which the receiver refuses.
- A `pair` which meets a file it did not write names that file and replaces nothing. When that file is a registration which names a receiver present in another data folder, the refusal names that data folder too and says that the installation there stops receiving listings from this browser when the file is moved.
- A registration recorded below another home folder gets the list of files to move, not the commands.
- The folder of the old copy is flushed between removing that copy and replacing the record.

Verify with `tests/browser-pairing`, which uses temporary home folders and no real browser. With two real packages of different revisions, `tests/desktop-distribution/linux_installed.py` also compares the paired copy with the receiver of the installed release. No workflow starts it; run it by hand as an ordinary user: `python3 -B tests/desktop-distribution/linux_installed.py EARLIER.tar.gz LATER.tar.gz`. It uses a temporary home folder of its own.

## On Linux, a browser installed as a Snap or a Flatpak

A Snap or a Flatpak runs the browser in a sandbox. The browser does not look where pairing writes the registration, or it cannot start the receiver outside the sandbox. Kareero does not support such a browser yet. Ubuntu's own Firefox and Chromium are Snaps. The receiver, its launch checks, the registration and the record are the same as before, and nothing here is a security check.

### What Kareero looks for

One table in the [registration tool](../../../tools/pair_listing_browser.py) says for each browser and kind of package what its name is and whether Kareero supports it, so that one entry can change alone. Every entry is unsupported now: the Snaps `firefox` and `chromium` and the Flatpaks `org.mozilla.firefox`, `com.google.Chrome`, `org.chromium.Chromium` and `com.microsoft.Edge`.

- A Snap is installed when `current` exists below `/snap/NAME` or `/var/lib/snapd/snap/NAME`.
- A Flatpak is installed when `app/ID/current` exists below `/var/lib/flatpak`, `~/.local/share/flatpak`, `$XDG_DATA_HOME/flatpak` or `$FLATPAK_USER_DIR`.
- An ordinary copy is found by its real program files, never by a command alone, which on Ubuntu only starts the Snap. Chrome is `/opt/google/chrome/chrome`, Edge `/opt/microsoft/msedge/msedge`, Chromium its program in `/usr/lib/chromium`, `/usr/lib64/chromium` or `/usr/lib64/chromium-browser`. Firefox is a folder with `libxul.so`: any `firefox*` folder below `/usr/lib*` or `/opt`, or the folder of a `firefox`, `firefox-esr`, `firefox-beta`, `firefox-devedition` or `firefox-nightly` found in `PATH`.
- A Firefox whose `platform.ini` says it is older than 153, which the add-on needs, is not a copy to send a person to. One whose version cannot be read counts.

Custom Flatpak installations, browsers inside containers and an archive of Mozilla which is neither below `/opt` nor in `PATH` are not found.

### What the person reads

`unpair` looks at none of this. Without a Snap or Flatpak of the chosen browser, `pair` does what it did before, plus the last sentence below.

When the only copy found of the chosen browser is in a sandbox, `pair` ends with exit code 1 before it creates or changes anything. The words are, in this order:

1. "Nothing was paired.", or "The existing pairing was not changed." when an installation record exists.
2. That the only copy found is a Snap or a Flatpak, which Kareero does not support yet; for a Firefox which is too old, its folder and the version needed.
3. The next step, which names the kind of package: Firefox 153 or newer as Mozilla's own deb or rpm package; Google Chrome or Microsoft Edge from their makers as a deb or rpm package; Google Chrome instead of Chromium, and instead of Edge on ARM64. When a pairing is recorded, unpairing it comes first, except for a Firefox pairing when Firefox is what to install: that one needs no new pairing.
4. Last, how to go on with another copy: run the command again with `--not-sandboxed`. The choice is not recorded.

When an ordinary copy is there too, pairing works and says which folder's browser to send listings from. After pairing with `--not-sandboxed` it says that the pairing is for the copy outside a Snap or Flatpak. Every successful `pair` ends with "The connection is confirmed when a first listing arrives in the Browser inbox."

When a browser is paired and its only copy found is in a sandbox, `status`, `install` and `rollback` say on standard error that listings from it may never arrive, what to do, and that nothing has to change for a person who uses another copy which is neither a Snap nor a Flatpak. They change no file, exit code or JSON because of this. "You do not need to pair again" is left out when they have just advised pairing again.

The installed manager passes `--not-sandboxed` on, and after the refusal of the registration tool it adds nothing.

### Acceptance

- For each browser with only a Snap or Flatpak, `pair` is refused and the home folder is unchanged, also when a pairing is recorded.
- With an ordinary copy too, pairing works and names its folder. A command which only starts the Snap, and an older Firefox, do not count.
- `--not-sandboxed` pairs, and `unpair` works with only a sandboxed copy present.
- `status`, `install` and `rollback` keep exit code and JSON and write nothing for this, and the commands they print lead to a working pair.
- A refusal is the last thing printed.

Verify with `tests/browser-pairing`. Its tests start the tools with the hidden option `--system-root`, which replaces `/` for what is looked for here, so that they do not depend on the browsers of the computer. No real Snap, Flatpak or browser is started by these tests.
