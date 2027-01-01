# First use of Panta after a stop

This applies to the Panta request history (`swiss-listing-access/request-budget.sqlite3`) and to kept sources, on Linux, Windows and macOS. It comes after the [kept search](../../resume-retained-panta-collection/contracts/retained-search.md) work, which builds a new history on Linux inside a private staging folder and publishes the folder last, closes an interrupted request after two minutes, and reads an empty kept-source file as "nothing kept". Not built yet: see [tasks](../tasks.md).

Today a stop during the first creation can leave a history which every later attempt refuses: the person reads "Kareero could not confirm the local operation" before confirming anything.

## Three shapes are an unused history

1. A private empty `swiss-listing-access` folder.
2. A folder which holds only a private empty ledger.
3. The same, with the journal of the ledger's own first save.

Each is treated as never used. Everything else keeps the present refusal: unknown content, an extra file, a link, a redirected or exchanged object, or a folder which others can write to. A refusal sends nothing and changes nothing.

## Rules

- Review writes nothing to an unfinished history. Only **Confirm** opens and fills it. On macOS a first review creates the history as it does today.
- "New" is decided under SQLite's writer lock from an empty database, not from which connection made the folder. The second of two windows then finds the tables and keeps their counts.
- The ledger is filled in place. A temporary name inside the folder would leave an extra file after a stop.
- A connection which has seen an entry never creates a history after that entry disappears.
- Reading kept sources beside an empty file answers "nothing kept" at once. The present 500 ms wait is removed, and its test changes on purpose.
- The first kept source saves beside an empty file.
- The request charge, the transport, the holds and limits, and the format of the history do not change.

The retained search contract says "Never initialize an empty directory discovered on a second lookup" and "Only the creator of the fresh provider directory may initialize its database". The change which builds this page replaces both sentences with these rules first.

The [kept source contract](../../panta-current-contract/pending-source-readback.md) says that a read must not take an uninitialized database for a verified empty store, and asks to verify that a stalled empty file fails closed. The same change replaces both for an empty kept-source file: it reads as "nothing kept" and the first kept source saves beside it. A nonempty invalid or unsupported store still fails closed and is not rewritten.

After a confirmation the search continues as on a first use. No new words are needed.

## Acceptance

| Criterion | Verification |
| --- | --- |
| For each shape and each stop of a first creation, review writes nothing, and Confirm makes one request to the test transport and one counted attempt. | Tests of `panta-source` with a killed second process, on Linux and Windows. |
| Unknown content, an extra file, a link or a folder which others can write to stays refused, sends nothing and is unchanged. | The same tests compare every byte. |
| Two windows confirming at once count every request. | A two-process test. |
| The first kept source saves beside an empty file, and reading it does not wait. | Tests of the kept-source store. |

Nothing is promised for macOS about interrupted saves until a macOS job runs these tests.
