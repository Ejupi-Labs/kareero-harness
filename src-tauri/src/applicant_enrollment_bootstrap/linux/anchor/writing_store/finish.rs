//! A save that stopped between its history entries, finished at the current
//! applicant's explicit request. Every step is taken only when the database is
//! exactly what the last history entry, or the one change it started, leaves.
use super::{direction::OperationStep, *};
use private_sqlite::restore_prepared_pair;

const JOURNAL_HEADER_BYTES: usize = 28;
// SQLite writes this signature when it syncs the journal, before it changes any
// database page.
const JOURNAL_SIGNATURE_BYTES: usize = 8;

/// What the last history entry and the database still lack.
#[derive(Clone, Copy)]
enum Remaining {
    Nothing,
    /// The change was started and never reached the database.
    Abandon,
    /// The request is in the database without the entry that witnesses it.
    WitnessIntent,
    Settle {
        started: bool,
    },
    /// The result is in the database without the entry that witnesses it.
    WitnessResult(Phase),
}

fn remaining(
    ledger: &Ledger,
    last: &LastEntry,
    scope: &[u8; 32],
) -> Result<Remaining, Unconfirmed> {
    let now = ledger.fingerprint(scope).map_err(|_| Unconfirmed)?;
    let unchanged = now == last.ledger;
    if matches!(
        last.phase,
        Phase::Genesis | Phase::Settled | Phase::Conflict
    ) {
        return unchanged.then_some(Remaining::Nothing).ok_or(Unconfirmed);
    }
    if unchanged && last.phase == Phase::IntentStarted {
        return Ok(Remaining::Abandon);
    }
    let (intent, outcome) = ledger
        .operation_proof(last.operation, scope)
        .map_err(|_| Unconfirmed)?;
    if intent != last.intent {
        return Err(Unconfirmed);
    }
    let before = |step| {
        ledger
            .fingerprint_before(last.operation, step, scope)
            .is_ok_and(|earlier| earlier == last.ledger)
    };
    match (last.phase, outcome) {
        (Phase::IntentStarted, OperationOutcome::Pending) if before(OperationStep::Reservation) => {
            Ok(Remaining::WitnessIntent)
        }
        (Phase::IntentClosed, OperationOutcome::Pending) if unchanged => {
            Ok(Remaining::Settle { started: false })
        }
        (Phase::SuccessorStarted, OperationOutcome::Pending) if unchanged => {
            Ok(Remaining::Settle { started: true })
        }
        (Phase::SuccessorStarted, OperationOutcome::Settled(_))
            if before(OperationStep::Settlement) =>
        {
            Ok(Remaining::WitnessResult(Phase::Settled))
        }
        (Phase::SuccessorStarted, OperationOutcome::Conflict(_))
            if before(OperationStep::Settlement) =>
        {
            Ok(Remaining::WitnessResult(Phase::Conflict))
        }
        _ => Err(Unconfirmed),
    }
}

// The same test the pinned database layer applies before it admits a journal.
fn journal_active(journal: &File) -> Result<bool, Unconfirmed> {
    if journal.metadata()?.len() == 0 {
        return Ok(false);
    }
    let mut header = [0; JOURNAL_HEADER_BYTES];
    journal.read_exact_at(&mut header, 0)?;
    Ok(header != [0; JOURNAL_HEADER_BYTES])
}

struct Stopped {
    last: LastEntry,
    /// The history ends in part of an entry.
    cut_short: bool,
    /// A database transaction stopped and its journal has not restored it.
    in_transaction: bool,
}

// A transaction runs only between a start entry and the entry that closes it.
fn stopped(ready: &ReadyStore<'_>) -> Result<Stopped, Unconfirmed> {
    let last = ready.history.last_entry(&ready.identity.scope()?)?;
    let in_transaction = journal_active(&ready.journal)?;
    if in_transaction && !matches!(last.phase, Phase::IntentStarted | Phase::SuccessorStarted) {
        return Err(Unconfirmed);
    }
    Ok(Stopped {
        cut_short: last.complete != ready.history.length(),
        last,
        in_transaction,
    })
}

/// Whether finishing can continue from what is stored. This reads only, so an
/// unfinished transaction is compared after its journal restores it.
pub(super) fn interrupted(owner: &HeldWritingOwner<'_>) -> Result<bool, Unconfirmed> {
    let ready = ReadyStore::open_with(owner, |file, _| HistoryWitness::held(file))?;
    let found = stopped(&ready)?;
    if found.in_transaction {
        return Ok(true);
    }
    let ledger = ready.read_ledger(PairContent::Passive(&ready.pair_contents))?;
    let remaining = remaining(&ledger, &found.last, &ready.identity.scope()?)?;
    Ok(found.cut_short || !matches!(remaining, Remaining::Nothing))
}

// SQLite's own recovery restores the database that preceded the transaction. A
// journal that was never synced has nothing to restore: clearing its header ends
// it as a completed transaction does.
fn restore(ready: &ReadyStore<'_>) -> Result<(), Unconfirmed> {
    let content = PreparedRegistryContent::new()?;
    content.watch(&ready.main)?;
    content.watch(&ready.journal)?;
    let journal = OpenOptions::new()
        .read(true)
        .write(true)
        .open(descriptor_path(&ready.journal))?;
    if !content.begin_pager_write() {
        return Err(Unconfirmed);
    }
    let mut signature = [0; JOURNAL_SIGNATURE_BYTES];
    ready.journal.read_exact_at(&mut signature, 0)?;
    if signature == [0; JOURNAL_SIGNATURE_BYTES] {
        journal.write_all_at(&[0; JOURNAL_HEADER_BYTES], 0)?;
        journal.sync_all()?;
        return ready
            .custody(&journal, PairContent::Writing(&content))
            .current()
            .then_some(())
            .ok_or(Unconfirmed);
    }
    let custody = ready.custody(&journal, PairContent::Writing(&content));
    restore_prepared_pair(custody.prepared(&journal), &custody).map_err(|_| Unconfirmed)
}

// Restore an unfinished transaction and remove part of an entry, each only
// after the stored state is one that finishing can continue from.
fn prepare_stopped(owner: &HeldWritingOwner<'_>) -> Result<(), Unconfirmed> {
    let mut ready = ReadyStore::open_with(owner, |file, _| HistoryWitness::held(file))?;
    let found = stopped(&ready)?;
    if found.in_transaction {
        restore(&ready)?;
        drop(ready);
        ready = ReadyStore::open_with(owner, |file, _| HistoryWitness::held(file))?;
        if journal_active(&ready.journal)? {
            return Err(Unconfirmed);
        }
    }
    let scope = ready.identity.scope()?;
    let ledger = ready.read_ledger(PairContent::Passive(&ready.pair_contents))?;
    remaining(&ledger, &found.last, &scope)?;
    if found.cut_short {
        ready
            .history
            .cut(owner.control_parent, found.last.complete, &scope)?;
    }
    ready
        .current(&ready.pair_contents)
        .then_some(())
        .ok_or(Unconfirmed)
}

pub(super) fn finish(
    owner: &HeldWritingOwner<'_>,
    observe: &mut impl FnMut(WritingStorePoint) -> Result<(), Unconfirmed>,
) -> Result<PendingWritingStore, Unconfirmed> {
    if !matches!(owner.access, WritingAccess::Write) || !owner.current() {
        return Err(Unconfirmed);
    }
    // A store with nothing left to finish is opened as it is.
    if let Ok(existing) = read_ready(owner, Query::Open, observe)
        && existing.result.snapshot.pending.is_none()
    {
        return Ok(existing);
    }
    prepare_stopped(owner)?;
    let mut ready = ReadyStore::open(owner)?;
    let scope = ready.identity.scope()?;
    let last = ready.history.last_entry(&scope)?;
    let ledger = ready.read_ledger(PairContent::Passive(&ready.pair_contents))?;
    let step = remaining(&ledger, &last, &scope)?;
    if matches!(step, Remaining::Abandon) {
        let length = last.complete.checked_sub(history::FRAME_BYTES);
        ready
            .history
            .cut(owner.control_parent, length.ok_or(Unconfirmed)?, &scope)?;
    }
    if matches!(step, Remaining::Nothing | Remaining::Abandon) {
        return read_ready(owner, Query::Open, observe);
    }
    let intent = ledger
        .recorded_intent(last.operation)
        .cloned()
        .ok_or(Unconfirmed)?;
    if !ready.history.room_for_change() {
        return Err(Unconfirmed);
    }
    let PairWriter { content, journal } = PairWriter::open(&ready)?;
    let pager = PairContent::Writing(&content);
    let now = ledger.fingerprint(&scope).map_err(|_| Unconfirmed)?;
    let query = Query::Replay(intent.clone());
    let witnessed = match step {
        Remaining::WitnessResult(phase) => {
            ready.record_effect(pager, phase, Some(now), &intent)?;
            ready.observation(&ledger, &query)?
        }
        Remaining::WitnessIntent | Remaining::Settle { .. } => {
            if matches!(step, Remaining::WitnessIntent) {
                ready.record_effect(pager, Phase::IntentClosed, Some(now), &intent)?;
                observe(WritingStorePoint::IntentDurable)?;
            }
            if !matches!(step, Remaining::Settle { started: true }) {
                ready.record_effect(pager, Phase::SuccessorStarted, None, &intent)?;
                observe(WritingStorePoint::SuccessorStarted)?;
            }
            settle(&mut ready, &journal, pager, &intent, &query, observe)?
        }
        Remaining::Nothing | Remaining::Abandon => return Err(Unconfirmed),
    };
    let finished = finish_writing(ready, content, journal, query, witnessed, observe)?;
    drop(finished);
    // The reply opens a new visit, so it reports the store as opened.
    read_ready(owner, Query::Open, observe)
}
