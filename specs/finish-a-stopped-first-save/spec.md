# Finish a stopped first save

Closing Kareero, a crash or a power cut can stop the first save of a store. Today several stores then stay unusable: the page cannot be read and the next save fails. A person must be able to save again, and a finished save must still be there.

This specification states what Kareero must do. [Tasks](tasks.md) and [what is built](#what-is-built) show how far the code follows it. A requirement of a part which is not built describes what that part will do, not what Kareero does now.

| Part | Where it is specified |
| --- | --- |
| Ordinary stores: first save, start-up and power cut | This page |
| Protected Linux stores: words and states on the page | [Words after a stopped first save](contracts/words-after-a-stopped-first-save.md) |
| Followed companies | [Followed company contract](../follow-companies/contracts/followed-company.md#finish-or-set-up-again-after-a-stopped-first-follow) and [its format](../follow-companies/contracts/company-shelf-reader.md#set-up-again-entry-version-2) |
| Private notes | [Private note contract](../exclude-employer/contracts/keep-a-private-experience.md#set-up-private-notes-again) |
| Application reports | [Prior application history](../record-prior-application/contracts/prior-application-history.md#set-up-application-reports-again) |
| Protected employer exclusions | [Exclusion store contract](../exclude-employer/contracts/protect-the-original-exclusion-store.md#recovery-at-the-next-start) |
| Panta request history and kept sources | [First use of Panta](contracts/panta-first-use.md) |

## What is built

Built:

- The `ordinary-store` crate: the file checks, the header reader, the end of a stopped save, the publication of a new store, the three answers about one store, its creator and the one function for the save setting (FR-01 to FR-03, FR-05 except the choice of each caller in way 3, FR-07).
- The list of saved connections and the action marker: FR-04, FR-06, their part of FR-11 and of FR-14, and the durable rename of the marker. The desktop and `kareero-connection-secret` end their leftovers when they start.
- The application follow-up and the portal passwords: FR-04, FR-05 and FR-14 for both. A new file is published complete, the passwords at format 2, a format 1 file still upgrades, and a removed password is still overwritten. The follow-up appears and saves, and the passwords are an empty list which takes a new one. The first record is put into a new file by saves of its own: one for a follow-up, several for a sign-in. A stop in one of those, or in any later save, leaves a journal beside a store, and a read beside it fails. The desktop and `kareero-cli` end such a save of either store when they start, so the page opens again after a restart; the next save to that store ends it too. That includes the second of the two saves with which earlier versions set up a password file.
- The browser inbox: FR-04, FR-05 and FR-14. A new file is published complete, at format 1 as before, and an unfinished first save reads as an empty inbox and is filled by the next listing or browser check. The browser's helper, which runs on Linux only, answers that a listing is saved only after the save has committed. The first listing is put into a new inbox by a save of its own. A stop in it, or in any later save, leaves a journal beside a store, and a read beside it can fail. The desktop and `kareero-cli` end such a save when they start; the next save to the inbox ends it too. The browser whose send was stopped [settles it with a check](#what-a-person-sees).
- The start-up recovery of the protected stores on Linux: application reports, private notes, employer exclusions and followed companies, each with its own result. It never removes a journal which an owner record names.
- Private notes on Linux: the note page says the state of a store which cannot be read, [sets up again](../exclude-employer/contracts/keep-a-private-experience.md#set-up-private-notes-again) after a stopped first save and finishes a later save which the start could not end, with the [shared words](contracts/words-after-a-stopped-first-save.md).
- Application reports on Linux: Application history says the state of the reports which cannot be read, [sets up again](../record-prior-application/contracts/prior-application-history.md#set-up-application-reports-again) after a stopped first save and finishes a later save which the start could not end, with the same words.

Not built: every other store of the table below behaves as described under [without the rule](#without-the-rule). There is no `recover_stopped_saves` and no table at start: `kareero-cli` (also the Linux campaign worker) ends the Agent history, the follow-up, the portal passwords and the browser inbox, the installed Windows campaign worker ends only the Agent history, and the desktop ends the Agent history, the two connection files, the follow-up, the portal passwords and the browser inbox, then starts the scheduler, then recovers the protected stores. The document stores keep their recovery on every opening and the Agent history its own. FR-08, FR-09, FR-10, FR-12, FR-13, FR-15 and FR-16 are not built, and FR-14 only for the stores named above. The page of followed companies does not offer to set up or finish its [protected store](#rules-which-stay) yet. [Panta](contracts/panta-first-use.md) keeps its present behaviour.

## Rules which stay

For protected stores:

- No store retries a save by itself. A retry is always one deliberate action of the person.
- A copied, moved, linked or replaced folder or file is refused and left unchanged.
- A missing file of a finished save is never recreated, and never read as "nothing saved".
- A file Kareero cannot prove to be its own stays byte for byte unchanged.

Ordinary stores carry no record of their original files, so their limits are narrower. Kareero fills or rolls back a file only when it can show that it is the store's own. An empty file or a leftover of a stopped save which is a link, has two names, belongs to another user or can be written by others (modes are not checked on Windows) stays byte for byte unchanged, and so does a file with another id or an unknown version. A complete store is opened by the store's own rules, as before: a complete list of connections or action marker which others can write is still opened and changed. A store with no file and no side file reads as "nothing saved", and the next save creates it. A copy which passes these checks is opened like the original. An empty file of this user is taken as an unfinished first save when it meets the ownership rule of its store. The follow-up, the passwords and the browser inbox accept only a file which its owner alone can read and write (modes are not checked on Windows): an empty inbox file which others can read, as `touch` often makes one, stays refused for reading and saving, also after a start. Kareero itself makes these files so.

## Ordinary stores

An ordinary store is a SQLite file in the application's data folder which Kareero opens without the protections of an enrolled applicant. Several create an empty file under its final name and then add the tables. A stop between the two leaves one of three things:

1. an empty file;
2. an empty file with a journal;
3. a file with some tables and a journal which leads back to nothing.

### Without the rule

The connections now follow the rule, so their row describes earlier versions. Every other row still holds. The [follow-up, the portal passwords and the browser inbox](#what-is-built) follow it too and have no row here.

| Store | Without the rule, after a stopped first save |
| --- | --- |
| `career-documents` | An empty file cannot be read. The document list and letter files fail until a plain import. A two-column save records the empty file as an existing store, so its one attempt ends unknown. |
| `history-mapping-drafts`, `campaign-document-packets`, `campaign-reviewed-materials` | Reads fail until the next save. |
| `provider-connections` | An empty file is refused. The page offers no **Set up**. Adding a connection with `kareero-connection-secret` fills it. |
| `goal-search` | A bare empty file works. With a journal, or partly written tables, a new search answers "unavailable". |
| `pending-panta-sources-v2` | Reads wait 500 ms and then fail. |

Stores which already publish a complete file (`application-packets`, `application-packet-closures`, `application-actions`, `goal-drafts`, `manual-listings`, `vacancy-sources`, `local-search-schedules`, `campaigns`) need no change for a first save. `goals`, `goal-vacancies` and `portal-authority` are repaired by their next ordinary opening. `career-profile` reads an empty file as empty. `goal-agent` is repaired at start.

`provider-connection-action-marker` needs no change for a first save: it is replaced as a whole and an empty file records nothing, as the [connection contract](../provider-connections/contracts/native-connections.md) states. A journal which an earlier version left beside it is not ended by a replacement. A read beside such a journal fails, also beside a new marker which replaced an empty one, so no connection change can start until the journal is ended.

## Requirements

### One shared rule

- **FR-01.** One crate, `src-tauri/crates/ordinary-store`, holds the store file checks, the header reader, the end of a stopped save and the publication of a new store. The application, `listing-inbox` and `provider-connections` use it. The protected Linux layer (`private-sqlite`) stays apart.
- **FR-02.** Each store describes itself once: its folder, file name, application id, accepted format versions, and whether only its owner may read it.
- **FR-03.** Looking at a store gives one of three answers:
  - **Nothing:** neither the file nor a side file exists.
  - **Unfinished first save:** a regular file of this user with one link, no `-wal` and no `-shm`, which meets the store's ownership rule, and is one of: an empty file without a journal; an empty file with a journal which records no pages, whether SQLite synced it or not; or a file whose header carries this store's own id and version and a change counter of one, beside a synced journal which records an original size of zero pages and the page size of that file. Every later save raises the counter, so a store with a finished later save is never taken for a first one.
  - **A store:** anything else. The store's own checks accept or refuse it as before.

  Ending a save follows the same proof and leaves the files unchanged when it fails: a file with a change counter above one is not rolled back against a journal which records an original size of zero pages, and an empty file beside a journal which records pages is refused, also when that journal was never synced, because it may hold all that is left of the store.

  Another process may end a leftover while Kareero looks. A look which would answer "a store" is repeated, at most eight times in all, while the store file or its journal changes during it or the store file is empty: ending the leftover of an empty store makes a journal and removes it again, which leaves the files as they were. Ending a save is repeated in the same way before it refuses. This is so that a roll back in progress is not taken for a store.

  Two processes which end the same leftover can each hold the lock which the other needs. Ending a save which finds the files busy is therefore tried again, after a wait of random length, so that the two do not stay in step. After the first busy answer the tries go on for about 500 ms, however long the first one took, before the answer is "busy".
- **FR-04.** A reader answers an unfinished first save as it answers "nothing", writes nothing and waits for nothing.
- **FR-05.** A creator works as follows:
  1. Nothing there: build the tables, id and version in a private temporary file named `.<store>-init-*`, close it, check it, rename it without replacing and sync the folder.
  2. Unfinished first save: take SQLite's writer lock, which rolls the file back to empty, check again that it is empty and add the tables in that same file.
  3. Another process finished first: an ordinary caller opens that store. The two-column save refuses, as before.
  4. The file system cannot rename without replacing: create the final name exclusively and add the tables there. A stop then leaves an unfinished first save. No hard link is used, because a stop between link and unlink leaves two links and such a file stays refused.

  The store's folder exists before this: the store creates it under its own rules. A creator keeps the whole first save in memory until it commits, however large, so that no page is in the file before the first one, which names the store. A creator which finds a store, or anything it cannot prove to be unfinished, writes nothing. While another process is still filling the file it answers "busy" after 500 ms.
- **FR-06.** A new marker or catalog file is readable only by its owner; for the marker this is the complete file which a replacement writes. SQLite itself created the existing ones, normally with mode 0644, so for these two stores a file and journal which no one else can write are accepted.
- **FR-07.** `goals`, `goal-search`, `career-profile` and `credentials` carry no application id. Before recovery they must show id 0, a known format version, the rollback header, the page size of a new SQLite database (4096 bytes, which none of them changes) and the matching change counter. Another file is not rolled back.
- **FR-08.** The document store answers "absent" for an unfinished first save, and the creation of a claimed two-column store may fill one. The claim and the imported bytes are otherwise unchanged.

An old empty marker or catalog does not prove that no connection action had started, because earlier versions saved the marker without syncing the journal's removal. Kareero accepts it as "nothing saved" all the same. These actions only set up, connect, disconnect or revoke, nothing is sent to an employer, and the page shows the real connections.

### The moment of recovery

- **FR-09.** A process ends leftovers when it starts. One function, `recover_stopped_saves(root)`, keeps the present recovery of the Agent history and then ends an interrupted save in every store of the table below. It is called by the desktop, by `kareero-cli` (also the Linux campaign worker) before any command, and by the installed Windows campaign worker before its scheduler. A busy or unknown file stays unchanged and does not stop the next store.
- **FR-10.** The desktop works in this order: data folder, ordinary stores, protected stores, Panta request history, scheduler, window. Today the scheduler starts before the protected stores.
- **FR-11.** An opening for writing ends a leftover too, because SQLite does so. A read-only opening never does. The marker is never opened for writing in place, so only the function of FR-09 ends a journal beside it, and it does so before the marker is read or replaced. The four document stores keep their recovery on every opening. `kareero-connection-secret` opens the catalog without recovery, so it calls the crate's function for the marker and the catalog first.

### The stores

Each row is ended at start-up. "Setting" is the change to the save setting of [a finished save](#a-finished-save-survives-a-power-cut). "Full" below means `synchronous=EXTRA` with `fullfsync=ON`.

| Store file | Setting today | After | Why a finished save matters |
| --- | --- | --- | --- |
| `goals` | EXTRA | Full | The person's own work |
| `goal-drafts` | EXTRA | Full | The person's own work |
| `goal-search` | EXTRA | Full | The person's own work |
| `career-profile` | EXTRA | Full | The person's own work |
| `goal-vacancies` | EXTRA | Full | The person's own work |
| `pending-panta-sources-v2` | EXTRA | Full | The person's own work |
| `manual-listings` | EXTRA | Full | The person's own work |
| `vacancy-sources` | EXTRA | Full | The person's own work |
| `application-packets` | EXTRA | Full | The person's own work |
| `career-documents` | EXTRA | Full | The person's own work |
| `history-mapping-drafts` | EXTRA | Full | The person's own work |
| `campaign-document-packets` | EXTRA | Full | The person's own work |
| `campaign-reviewed-materials` | EXTRA | Full | The person's own work |
| `campaigns` | EXTRA | Full | Approvals and run counts |
| `local-search-schedules` | EXTRA | Full | Run counts and pauses |
| `portal-authority` | EXTRA | Full | Approvals and pauses. No product caller was found; the row is a precaution |
| `application-actions` | FULL | Full | A claim made before the test portal |
| `provider-connection-action-marker` | Full on the new file, then a durable rename | Full on the new file, then a durable rename | Shows an unfinished sign-in or revocation |
| `provider-connections` | Full | Full | A disconnected account must not return |
| `credentials` | Full | Full, still overwriting deleted data | A removed password must not return |
| `application-followup` | Full | Full | Replies and reminders the person typed |
| `browser-listings` | Full | Full | The browser was told that the listing is saved |

Files with their own rule, and why:

| Store | Rule |
| --- | --- |
| `goal-agent` | Keeps its own recovery and [second commit](../goal-agent-session/plan.md#end-an-interrupted-save-of-the-history-at-start). It prevents a second send. |
| `request-budget` | The Panta ledger, [opened under its own rules](contracts/panta-first-use.md). It receives `fullfsync`. |
| `application-packet-closures` | Never written in place. It is published by a synced rename, and its temporary file receives `fullfsync`. |
| `provider-connection-action-lock` | Holds no content. |
| `saved-cv-inspection-custody` | Inspection build only. |
| `applicant-registry`, `followed-companies`, `prior-application-reports`, `employer-exclusions`, `private-employer-experiences`, `direction` | Protected Linux stores. They end a save with a synced journal header and are recovered under their own custody. No setting changes. |

- **FR-12.** A test collects every `.sqlite3` name in product source and compares it with the table, the second list and a list of names used only in tests. A new name fails until it has a row or a reason.
- **FR-13.** Confirming a goal draft writes `goals` and `goal-drafts` in one save over two files. SQLite decides it from a shared third file, so either order of recovery gives the same result.

Which programs open which files does not change: the desktop, the command line and the campaign worker use the data folder on each system; the browser's helper also opens `browser-listings`, `kareero-connection-secret` the marker, lock and catalog, and `kareero-documents` the documents and history drafts.

### A finished save survives a power cut

An ordinary save ends when SQLite removes the rollback journal. Linux keeps that removal once the folder is synced, which `synchronous=EXTRA` does. SQLite ignores the request on Windows, and on macOS the folder receives only a plain sync, which can stay in the disk's cache.

- **FR-14.** Every ordinary store sets `synchronous=EXTRA` and `fullfsync=ON` when it opens for writing, and reads EXTRA back. One function of the crate does both. The protected stores are unchanged.
- **FR-15.** On Windows and macOS only, the bundled SQLite cuts the journal to zero length and syncs it before it closes and removes it, as its own TRUNCATE mode does. This applies only to a commit, only with EXTRA, and not to a save over two files. If the cut or its sync fails, the commit reports an error. Once the cut is synced the save is finished: if the removal then fails, for example because another program holds the file, the commit reports success and leaves the empty journal.
- **FR-16.** Kareero's passive readers and the first-save rule treat an empty journal as no journal, because it can undo nothing.

The marker is finished by the rename which replaces it, not by the removal of a journal. After the rename its folder is synced on Linux and macOS, and on Windows the rename is made with write-through. The [connection contract](../provider-connections/contracts/native-connections.md#after-a-save-which-reports-an-error) states what Kareero does when a save or a sync reports an error.

Confirming a goal draft is not covered by FR-15. Cutting one journal before the other could separate the goal from its draft. On Windows and macOS a power cut may undo that whole confirmation; the draft is then pending again and can be confirmed once more.

FR-14 adds one folder sync for a store which used FULL. FR-15 adds one flush to each save on Windows and macOS. Before the change is merged, the time of a save is measured for each changed store, and on Windows after the change to SQLite.

Measured once for the follow-up and the portal passwords, through each store's own functions, on a Linux computer (64-bit ARM with ten processors, an NVMe disk and btrfs) in an unoptimised test build, as the median of 50 saves: 4.9 ms to save a reply, and 5.1 ms to open the password catalog and add a sign-in. Measured in the same way for the browser inbox, on the same kind of computer: 7 ms to answer a browser message which saves a listing into an existing inbox.

## Linux, Windows and macOS

| | Linux | Windows | macOS |
| --- | --- | --- | --- |
| First save and start-up of ordinary stores (FR-01 to FR-13) | Applies | Applies | Same code. Nothing is promised about interrupted saves |
| Publication of a new file | Rename which does not replace | `MoveFileExW` without replacing, with write-through | `renamex_np` with the exclusive flag |
| "Private" file | Owner, mode and one link | Regular file, one link, no redirection. Modes are not checked | Owner, mode and one link |
| Power cut (FR-14 to FR-16) | The setting is enough | The setting and the change to SQLite | Same code. Nothing is promised about power cuts |
| Protected stores | Applies | No protected stores | No protected stores |
| Panta first use | Applies | Applies | Same code. Nothing is promised about interrupted saves |

No macOS job runs these tests. No text may promise anything for macOS about interrupted saves or power cuts until one does.

## Stored data and earlier versions

- Tables, ids and format versions of ordinary stores do not change. An earlier Kareero opens them as before.
- A marker or catalog created new has mode 0600.
- A stop can leave a temporary `.<store>-init-*` file with tables and no personal data. It is never read.
- Every empty file or folder named above which meets the ownership rule of its store opens as "nothing saved yet".

## What a person sees

These are the words once each part is built; today only the connections, the follow-up, the portal passwords and the browser inbox behave so. Ordinary stores need no new words for a first save. On Linux and Windows, after a stopped first save the list, form or button is the one of a first use. Nothing is promised here for macOS.

| Store | What the person sees |
| --- | --- |
| Documents, history drafts, packets, reviewed materials | An empty list, without an error |
| Follow-up | An empty follow-up, and the form. After a stop while the first reply or reminder was saved, once Kareero has started again |
| Portal passwords | An empty list. On Windows **Add sign-in**; on Linux the terminal command adds one. After a stop while the first sign-in was added, once Kareero has started again, the list shows what was saved, with the same way to add one |
| Browser inbox | An empty inbox. The next listing which reaches the browser's helper is saved. After a stop while the first listing was saved, the inbox is empty once Kareero has started again, and such a listing is saved with or without that start. The browser whose send was stopped settles it with **Check review status**: the helper records the attempt, answers that it was not saved and [refuses a late copy](../keep-a-public-lever-posting/contracts/settle-an-unconfirmed-send.md), and with the extension which knows this answer another listing can be sent. On Linux an update [gives a paired browser the new helper](../firefox-listing-recovery/contracts/paired-witness.md#on-linux-the-receiver-follows-the-active-release); the browser has to be paired again only if the installer says that it could not |
| Connections | "Not connected", with **Set up**, and no previous action |
| Search | A new search starts |

When reading a follow-up, the portal passwords or the browser inbox fails again after it has just failed, the page also says: "If it still cannot be read, close Kareero and open it again." A start ends a save which was stopped while Kareero stayed open. The passwords page adds the sentence only after its message that the local portal password manager is unavailable. The linked browser listings on a goal page read the same inbox and do not add it.

## Acceptance

A row which names a store or a step that is not built has not been run.

| Criterion | Verification |
| --- | --- |
| Each stop and each hand-made shape gives the answer of FR-03. A refused shape stays byte for byte unchanged. | Tests of the crate (`ordinary-store/tests/first_save.rs`): empty, empty with each journal, an empty file beside a synced and an unsynced journal which records pages, a leftover which is rolled back during a look or a recovery, a journal which comes and goes beside an empty file, another page size in the journal, a store with a later save beside a journal which records none, a stop inside a first save larger than SQLite's page cache, two links, writable by others, another id, id 0 with an unknown version, a WAL file. |
| Two creators leave one winner, and an unsupported rename still gives a working first save which a stop does not close. | The same tests, with two processes and with a rename which reports "unsupported". |
| For every store of the table, after a stop at each point the public list is empty or "nothing", the first save works and reads back. | One table test through the public functions. A second process is killed at: file created, journal not synced, journal synced with no page written, pages written, before and after publication. |
| Marker and catalog with mode 0644 work, also with a journal which an earlier version left from a later save. An empty marker with such a journal allows a change, also after it was already replaced. | Files made through the earlier opening, not by hand. |
| A new marker and a new catalog have mode 0600 (FR-06). | Tests of `provider-connections` on Linux read the mode after the first set up. |
| When another process fills the file between the claim and the creation, the two-column save refuses, leaves that file unchanged and imports nothing twice (FR-05, FR-08). | A test of the document store which creates the other store while the save is paused after its claim. |
| After a stop at each point of the saves which put the first record into a new follow-up, password or inbox file, the next start ends it: the follow-up is empty and saves a reply, the password list can be read and takes a sign-in, and the inbox is empty and saves a listing. | Tests which kill a second process inside those saves, then call what the start calls and use the public functions, on Linux and Windows. A test of the desktop's start (Linux) and one which runs `kareero-cli` (Linux) show that both call it. |
| The desktop ends leftovers in the ordinary stores and then the protected ones before the scheduler starts and the window opens (FR-10). | A test of the start function which records the order of its steps. |
| `kareero-connection-secret` ends a leftover in the marker and in the catalog before it reads them (FR-11). | A test which runs the tool as a process on each store with a synced and an unsynced journal. |
| A password file of format 1 still upgrades, a new one is published at format 2 in one step, and a removed password leaves no bytes in the file. | Tests of the portal password store which read the file's bytes after a removal. |
| The browser is told "saved" only after the commit. | `listing-inbox/tests/handoff/first_save.rs`: a process which serves the browser's message is stopped inside the save of the listing and gives no reply. `listing-inbox/tests/linux_host.rs` (Linux): after the helper's "saved" reply another process reads the listing. |
| After each stop of the first save of the inbox, and beside an empty file made by hand which only its owner can read, the inbox is empty without an error and writes nothing, and the next listing which reaches the helper is saved and visible. A file with another id stays refused. | The same tests, on Linux and Windows. |
| After each such stop, a browser check of the stopped send answers that it was not saved, and that same send is then refused. | `listing-inbox/tests/handoff/first_save.rs`, on Linux and Windows. |
| After start-up the first public read of every store shows the state before an interrupted save, and a new save works. A live writer and a foreign file stay unchanged. | `ordinary_stores/tests.rs` and `tests/stopped_save_command.rs`, with a synced and an unsynced journal for each of the 22 rows. A search stopped inside its first save starts after a restart. |
| The goal draft confirmation agrees in both recovery orders. | A kill test which recovers `goals` first and `goal-drafts` first. |
| Every writing connection of every row and of the Panta ledger reports `synchronous` 3 and `fullfsync` on. | The table test. Removing the setting from one store fails it. |
| On Windows a finished save is still there after a power cut, and the same test fails without FR-15. When another program holds the journal, the reply says saved and the record is there, or it says failed and the record is not. | A file layer which forgets every removal that no sync made durable, run on the Windows runner. The model keeps a synced folder on Linux and ignores it on Windows. No power cut was observed on hardware. |
| A new store name cannot be added unnoticed. | The name test of FR-12. |
| A second failed read of a follow-up, the passwords or the inbox says to close and open Kareero; the first does not, and a successful read starts again. | The tests of the three pages. |

Tests for a fault which was so far only read in the code are written first and seen to fail: a marker with mode 0644 and a leftover journal, and a goal search stopped inside its first save. Tests run on Linux and Windows in [the hosted checks](../../.github/workflows/check.yml).

## Outside this change

- Tightening the mode of existing marker and catalog files.
- Deleting temporary files which a stopped first save left.
- Repairing a first save which a power cut left without a valid SQLite header. It stays refused, because a wider rule could empty a foreign file. Building new stores under a temporary name removes the cause.
- A macOS job in the hosted checks.
