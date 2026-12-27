use super::*;
use std::fs;
use tempfile::tempdir;

const START: i64 = 1_800_000_000_000;
const LATER: i64 = START + 10;
const REPLY: i64 = START + 20;

fn setup() -> (tempfile::TempDir, Domain) {
    let dir = tempdir().unwrap();
    let domain = Domain::create(dir.path(), START).unwrap();
    (dir, domain)
}

fn original(domain: &Domain) -> Inspection {
    domain
        .first_response(&page(0, Some(7), &["first"]), START + 1)
        .unwrap();
    let initial = domain.inspect().unwrap();
    assert_eq!((initial.debits.len(), initial.receipts.len()), (1, 1));
    assert_eq!(initial.clock, START + 1);
    assert_eq!(initial.hold, 0);
    initial
}

#[test]
fn the_next_paid_read_reopens_the_original_page_with_or_without_a_repeat() {
    for repeat in [false, true] {
        let (dir, domain) = setup();
        let initial = original(&domain);
        let next = domain.propose(id(2), LATER).unwrap();
        assert_eq!(
            (next.ordinal, next.page, next.offset, next.retry),
            (2, 2, 7, false)
        );
        assert_ne!(next.operation, initial.debits[0].operation);
        let pending = domain.charge(next).unwrap();
        let charged = domain.inspect().unwrap();
        assert_eq!((charged.debits.len(), charged.receipts.len()), (2, 1));
        assert_eq!(charged.debits[1].state, "in_flight");
        assert!(domain.charge(next).is_err());
        assert_eq!(domain.inspect().unwrap(), charged);
        let issued = domain.poll(pending).unwrap();
        let keys: &[_] = if repeat { &["first", "new"] } else { &["new"] };
        let observed = issued.response(&page(7, Some(14), keys), REPLY).unwrap();
        domain.finish(&observed, REPLY, false).unwrap();
        let restored = domain.inspect().unwrap();
        assert_eq!(restored.receipts.first(), initial.receipts.first());
        assert_eq!((restored.debits.len(), restored.receipts.len()), (2, 2));
        assert_eq!(restored.page_summary, Some((1, 1, usize::from(repeat))));
        assert_eq!((restored.clock, restored.hold), (REPLY, 0));
        assert!(domain.propose(id(3), REPLY).is_err());
        assert!(domain.finish(&observed, REPLY, false).is_err());
        assert_eq!(domain.inspect().unwrap(), restored);
        assert!(domain.physical_current().unwrap());
        dir.close().unwrap();
    }
}

#[test]
fn both_paid_retries_preserve_the_first_success_and_exact_provider_hold() {
    let (dir, domain) = setup();
    domain.first_error(ReadFailure::Timeout, START + 1).unwrap();
    let first = domain.inspect().unwrap();
    let first_retry_at = START + 10_002;
    assert_eq!(first.debits[0].retry_at, first_retry_at);
    assert_eq!(first.hold, 0);
    assert!(domain.propose(id(2), first_retry_at - 1).is_err());
    let first_retry = domain.propose(id(2), first_retry_at).unwrap();
    assert_eq!(
        (
            first_retry.ordinal,
            first_retry.page,
            first_retry.offset,
            first_retry.retry
        ),
        (2, 1, 0, true)
    );
    assert_eq!(first_retry.operation, first.debits[0].operation);
    let worker = domain.poll(domain.charge(first_retry).unwrap()).unwrap();
    let first_success = worker
        .response(&page(0, Some(7), &["first"]), first_retry_at + 1)
        .unwrap();
    domain
        .finish(&first_success, first_retry_at + 1, false)
        .unwrap();
    let before_later = domain.inspect().unwrap();

    let later = domain.propose(id(3), first_retry_at + 2).unwrap();
    assert_eq!(
        (later.ordinal, later.page, later.offset, later.retry),
        (3, 2, 7, false)
    );
    let rate_at = first_retry_at + 3;
    let rate = domain
        .poll(domain.charge(later).unwrap())
        .unwrap()
        .rate_limited(rate_at)
        .unwrap();
    domain.finish(&rate, rate_at, false).unwrap();
    let held = domain.inspect().unwrap();
    let deadline = rate_at + 10_001;
    assert_eq!(
        (held.clock, held.hold, held.debits[2].retry_at),
        (rate_at, deadline, deadline)
    );
    assert!(domain.propose(id(4), deadline - 1).is_err());

    let retry = domain.propose(id(4), deadline).unwrap();
    assert_eq!(
        (retry.ordinal, retry.page, retry.offset, retry.retry),
        (4, 2, 7, true)
    );
    assert_eq!(retry.operation, later.operation);
    let issued = domain.poll(domain.charge(retry).unwrap()).unwrap();
    let settled = issued
        .response(&page(7, None, &["first", "new"]), deadline + 1)
        .unwrap();
    domain.finish(&settled, deadline + 1, false).unwrap();
    let cold = domain.inspect().unwrap();
    assert_eq!(&cold.receipts[..2], &before_later.receipts[..]);
    assert_eq!(
        (cold.debits.len(), cold.receipts.len(), cold.hold),
        (4, 4, deadline)
    );
    assert_eq!(cold.page_summary, Some((1, 1, 1)));
    assert!(domain.propose(id(5), deadline + 2).is_err());
    assert!(domain.physical_current().unwrap());
    dir.close().unwrap();
}

#[test]
fn an_unpaid_or_substituted_worker_cannot_settle_the_original_history() {
    let (dir, domain) = setup();
    let (foreign_dir, foreign) = setup();
    original(&domain);
    original(&foreign);
    let before = domain.inspect().unwrap();
    let next = domain.propose(id(2), LATER).unwrap();
    let mut offset = next;
    offset.offset += 1;
    let mut page_number = next;
    page_number.page = 1;
    let mut predecessor = next;
    predecessor.predecessor_digest[0] ^= 1;
    for changed in [offset, page_number, predecessor] {
        assert!(domain.charge(changed).is_err());
        assert_eq!(domain.inspect().unwrap(), before);
    }
    assert!(domain.propose(id(2), START - 1).is_err());
    let pending = domain.charge(next).unwrap();
    let debit_only = domain.inspect().unwrap();
    let foreign_next = foreign.propose(id(2), LATER).unwrap();
    let foreign_issued = foreign.poll(foreign.charge(foreign_next).unwrap()).unwrap();
    let wrong = foreign_issued
        .response(&page(7, None, &["new"]), REPLY)
        .unwrap();
    assert!(domain.finish(&wrong, REPLY, false).is_err());
    assert_eq!(domain.inspect().unwrap(), debit_only);
    let issued = domain.poll(pending).unwrap();
    assert_eq!(domain.inspect().unwrap(), debit_only);
    let result = issued.response(&page(7, None, &["new"]), REPLY).unwrap();
    assert!(domain.finish(&result, REPLY - 1, false).is_err());
    assert!(domain.finish(&result, REPLY, true).is_err());
    assert_eq!(domain.inspect().unwrap(), debit_only);
    domain.finish(&result, REPLY, false).unwrap();
    assert!(domain.physical_current().unwrap());
    foreign_dir.close().unwrap();
    dir.close().unwrap();
}

#[test]
fn a_rate_limit_and_forget_keep_exact_accounting_in_both_orders() {
    for remove_first in [false, true] {
        let (dir, domain) = setup();
        original(&domain);
        let next = domain.propose(id(2), LATER).unwrap();
        let worker = domain.poll(domain.charge(next).unwrap()).unwrap();
        let review = domain.review_removal(id(9)).unwrap();
        let original = domain.inspect().unwrap();
        let result = if remove_first {
            domain.forget(&review).unwrap();
            let removed = domain.inspect().unwrap();
            assert!(removed.removed);
            assert_eq!(removed.debits, original.debits);
            assert_eq!(
                (removed.receipts.len(), removed.metadata, removed.links),
                (0, 0, 2)
            );
            let result = worker.rate_limited(REPLY).unwrap();
            assert!(domain.finish(&result, REPLY, false).is_err());
            assert!(domain.finish_removed(&result, id(10), REPLY).is_err());
            assert_eq!(domain.inspect().unwrap(), removed);
            domain.finish_removed(&result, id(9), REPLY).unwrap();
            result
        } else {
            let result = worker.rate_limited(REPLY).unwrap();
            domain.finish(&result, REPLY, false).unwrap();
            let changed = domain.inspect().unwrap();
            assert!(domain.forget(&review).is_err());
            assert_eq!(domain.inspect().unwrap(), changed);
            let fresh = domain.review_removal(id(10)).unwrap();
            domain.forget(&fresh).unwrap();
            result
        };
        let cold = domain.inspect().unwrap();
        let deadline = REPLY + 10_001;
        assert!(cold.removed);
        assert_eq!(
            (
                cold.receipts.len(),
                cold.metadata,
                cold.links,
                cold.page_summary
            ),
            (0, 0, 2, None)
        );
        assert_eq!(
            (cold.hold, cold.clock, cold.debits[1].retry_at),
            (deadline, REPLY, deadline)
        );
        assert_eq!(cold.debits[0], original.debits[0]);
        assert!(domain.forget(&review).is_err());
        assert!(domain.finish_removed(&result, id(9), REPLY).is_err());
        assert_eq!(domain.inspect().unwrap(), cold);
        assert!(domain.physical_current().unwrap());
        dir.close().unwrap();
    }
}

#[test]
fn only_the_positive_removal_fence_withdraws_an_unpolled_later_charge() {
    let (dir, domain) = setup();
    original(&domain);
    let next = domain.propose(id(2), LATER).unwrap();
    let pending = domain.charge(next).unwrap();
    let review = domain.review_removal(id(9)).unwrap();
    domain.forget(&review).unwrap();
    let withdrawn = domain.removed_before_poll(pending, id(9), REPLY).unwrap();

    let removed = domain.inspect().unwrap();
    assert_eq!(removed.debits[1].state, "in_flight");
    assert!(domain.finish_removed(&withdrawn, id(10), REPLY).is_err());
    assert_eq!(domain.inspect().unwrap(), removed);
    domain.finish_removed(&withdrawn, id(9), REPLY).unwrap();
    let cold = domain.inspect().unwrap();
    assert!(cold.removed);
    assert_eq!((cold.links, cold.metadata, cold.receipts.len()), (2, 0, 0));
    assert_eq!((cold.clock, cold.hold), (REPLY, 0));
    assert_eq!(cold.debits[1].state, "finished");
    assert!(domain.physical_current().unwrap());
    dir.close().unwrap();
}

#[test]
fn the_original_profile_and_inactive_journal_are_required_for_cold_access() {
    let (dir, domain) = setup();
    original(&domain);
    let cold = domain.inspect().unwrap();
    let journal = dir.path().join(PROVIDER_DIRECTORY).join(JOURNAL);
    let original_journal = fs::read(&journal).unwrap();
    assert!(original_journal.len() >= 28);
    let mut interrupted = original_journal.clone();
    interrupted[..8].copy_from_slice(&[0xd9, 0xd5, 0x05, 0xf9, 0x20, 0xa1, 0x63, 0xd7]);
    fs::write(&journal, &interrupted).unwrap();
    assert!(domain.inspect().is_err());
    assert_eq!(fs::read(&journal).unwrap(), interrupted);
    fs::write(&journal, original_journal).unwrap();
    assert_eq!(domain.inspect().unwrap(), cold);

    let lease = fs::File::open(dir.path().join(PROVIDER_DIRECTORY)).unwrap();
    lease.try_lock().unwrap();
    assert!(domain.inspect().is_err());
    lease.unlock().unwrap();
    assert_eq!(domain.inspect().unwrap(), cold);

    let other = tempdir().unwrap();
    let old = other.path().join("original");
    fs::rename(dir.path().join(PROVIDER_DIRECTORY), &old).unwrap();
    fs::create_dir(dir.path().join(PROVIDER_DIRECTORY)).unwrap();
    assert!(domain.inspect().is_err());
    fs::remove_dir(dir.path().join(PROVIDER_DIRECTORY)).unwrap();
    fs::rename(old, dir.path().join(PROVIDER_DIRECTORY)).unwrap();
    assert_eq!(domain.inspect().unwrap(), cold);
    assert!(domain.physical_current().unwrap());
    other.close().unwrap();
    dir.close().unwrap();
}

#[test]
fn a_terminal_first_page_and_a_read_callback_cannot_advance_the_history() {
    let (dir, domain) = setup();
    domain
        .first_response(&page(0, None, &["first"]), START + 1)
        .unwrap();
    let terminal = domain.inspect().unwrap();
    assert!(domain.propose(id(2), LATER).is_err());
    let owner = domain.owner(false).unwrap();
    assert!(
        owner
            .read(|rows| {
                rows.execute("UPDATE provider SET hold_until=0 WHERE singleton=1", [])?;
                Ok(())
            })
            .is_err()
    );
    drop(owner);
    assert_eq!(domain.inspect().unwrap(), terminal);
    assert!(domain.physical_current().unwrap());
    dir.close().unwrap();
}
