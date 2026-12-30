use super::{prepared as adapter, *};
use adapter::{LedgerHead, SubmittedDecision};
use private_sqlite::{
    PreparedPair, PreparedPairCustody, PreparedPairResult, PreparedPairUse, PreparedRows,
    PrivateStore, PrivateStoreUnavailable, read_prepared_pair, write_prepared_pair,
};
use std::{
    cell::RefCell,
    fs::{self, File, OpenOptions},
    os::{
        fd::AsFd,
        unix::fs::{OpenOptionsExt, PermissionsExt},
    },
    path::Path,
};
use tempfile::TempDir;

const DIRECTORY: &str = "workspace";
const MAIN: &str = "exclusions.sqlite3";
const JOURNAL: &str = "exclusions.sqlite3-journal";

thread_local! {
    static LEDGER_LOADS: Cell<usize> = const { Cell::new(0) };
}

pub(super) fn observe_ledger_load() {
    LEDGER_LOADS.with(|loads| loads.set(loads.get() + 1));
}

fn id(value: u128) -> Uuid {
    Uuid::from_u128(value)
}

fn at(value: i64) -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(value).unwrap()
}

struct Fixture {
    path: TempDir,
    root: File,
    directory: File,
    main: File,
    account: Cell<Account>,
    review: RefCell<Option<Vec<u8>>>,
    retained: RefCell<Vec<Vec<u8>>>,
}

impl Fixture {
    fn new() -> Self {
        let path = tempfile::tempdir().unwrap();
        fs::set_permissions(path.path(), fs::Permissions::from_mode(0o700)).unwrap();
        let directory = path.path().join(DIRECTORY);
        fs::create_dir(&directory).unwrap();
        fs::set_permissions(&directory, fs::Permissions::from_mode(0o700)).unwrap();
        for leaf in [MAIN, JOURNAL] {
            OpenOptions::new()
                .create_new(true)
                .write(true)
                .mode(0o600)
                .open(directory.join(leaf))
                .unwrap()
                .sync_all()
                .unwrap();
        }
        File::open(&directory).unwrap().sync_all().unwrap();
        let metadata_handle = |path: &Path| {
            OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_PATH | libc::O_NOFOLLOW)
                .open(path)
                .unwrap()
        };
        Self {
            root: metadata_handle(path.path()),
            directory: metadata_handle(&directory),
            main: metadata_handle(&directory.join(MAIN)),
            path,
            account: Cell::new(Account {
                applicant: id(1),
                workspace: id(2),
                lineage: id(3),
                enrollment: id(4),
                selection: id(5),
                entry: id(6),
                goal: id(7),
                availability: StoreAvailability::Fresh,
            }),
            review: RefCell::new(None),
            retained: RefCell::new(Vec::new()),
        }
    }

    fn with_pair<T>(&self, write: bool, use_pair: impl FnOnce(PreparedPair<'_>) -> T) -> T {
        let journal = OpenOptions::new()
            .read(true)
            .write(write)
            .open(self.path.path().join(DIRECTORY).join(JOURNAL))
            .unwrap();
        use_pair(PreparedPair {
            main: PrivateStore {
                root_path: self.path.path(),
                root: self.root.as_fd(),
                directory_name: DIRECTORY,
                directory: self.directory.as_fd(),
                leaf_name: MAIN,
                leaf: self.main.as_fd(),
            },
            journal: journal.as_fd(),
        })
    }

    fn read<T>(&self, visit: impl FnOnce(&PreparedRows<'_>) -> NativeResult<T>) -> NativeResult<T> {
        self.with_pair(false, |pair| {
            read_prepared_pair(pair, self, |rows| {
                visit(rows).map_err(|_| PrivateStoreUnavailable)
            })
        })
        .map_err(|_| DecisionUnavailable)
    }

    fn write<T>(
        &self,
        visit: impl FnOnce(&PreparedRows<'_>) -> NativeResult<T>,
    ) -> PreparedPairResult<T> {
        self.with_pair(true, |pair| {
            write_prepared_pair(pair, self, |rows| {
                visit(rows).map_err(|_| PrivateStoreUnavailable)
            })
        })
    }

    fn freeze(&self, scope: DecisionScopeChoice) -> FrozenRequest {
        adapter::freeze_exclusion(
            self,
            |account| {
                Some(VerifiedEmployerEvidence {
                    account: *account,
                    company: id(11),
                    association: id(12),
                    observation: id(13),
                    observed_at: at(1_000),
                    cue: "Synthetic Rail Cooperative".to_owned(),
                })
            },
            scope,
        )
        .unwrap()
    }

    fn retain(&self, request: &FrozenRequest) {
        let bytes = request.as_bytes().to_vec();
        self.review.replace(Some(bytes.clone()));
        self.retained.borrow_mut().push(bytes);
    }

    fn submit(&self, expected: LedgerHead, request: &FrozenRequest, now: i64) -> SubmittedDecision {
        self.retain(request);
        let PreparedPairResult::CommittedCandidate(result) =
            self.write(|rows| adapter::submit(rows, self, expected, request, || at(now)))
        else {
            panic!("expected a committed prepared decision");
        };
        self.account.set(Account {
            availability: StoreAvailability::Established,
            ..self.account.get()
        });
        result
    }

    fn material(&self) -> [Vec<u8>; 2] {
        [MAIN, JOURNAL].map(|leaf| fs::read(self.path.path().join(DIRECTORY).join(leaf)).unwrap())
    }
}

// The prepared-pair service checks the fixture's original descriptors.
// The fixture supplies the synthetic account and review generations.
impl PreparedPairCustody for Fixture {
    fn originals_current(&self, _: PreparedPairUse) -> bool {
        true
    }
}

impl adapter::HeldAccount for Fixture {
    fn current(&self) -> Option<Account> {
        Some(self.account.get())
    }

    fn holds_intent(&self, intent: Intent, bytes: &[u8]) -> bool {
        match intent {
            Intent::LiveReview => self.review.borrow().as_deref() == Some(bytes),
            Intent::RetainedOriginal => self.retained.borrow().iter().any(|entry| entry == bytes),
        }
    }
}

#[test]
fn one_passive_ledger_supplies_the_shelf_and_exact_request_check() {
    let owner = Fixture::new();
    let original = owner.freeze(DecisionScopeChoice::ThisGoal);
    let first = owner.submit(LedgerHead::empty(), &original, 2_000);

    let observe = |expected: LedgerHead, rows_expected| {
        owner
            .read(|rows| {
                let before = LEDGER_LOADS.with(Cell::get);
                let ledger = adapter::passive_ledger(rows, &owner)?;
                assert_eq!(ledger.history().head, expected);
                let page = ledger.shelf(&owner, None)?;
                assert_eq!(page.rows.len(), rows_expected);
                let receipt = ledger.check_original(&owner, original.as_bytes())?.unwrap();
                assert_eq!(receipt.outcome, ReceiptOutcome::Excluded);
                assert_eq!(receipt.decision.original_request(), original.as_bytes());
                assert_eq!(receipt.decision.coverage.all_goals, rows_expected == 2);
                assert_eq!(LEDGER_LOADS.with(Cell::get), before + 1);
                Ok(())
            })
            .unwrap();
    };
    observe(first.head, 1);

    let other = owner.freeze(DecisionScopeChoice::AllGoals);
    let second = owner.submit(first.head, &other, 2_001);
    observe(second.head, 2);
}

#[test]
fn a_passive_ledger_requires_the_original_current_account_and_request_bytes() {
    let owner = Fixture::new();
    let original = owner.freeze(DecisionScopeChoice::AllGoals);
    owner.submit(LedgerHead::empty(), &original, 2_000);
    let account = owner.account.get();
    owner
        .read(|rows| {
            let ledger = adapter::passive_ledger(rows, &owner)?;
            owner.account.set(Account {
                selection: id(44),
                ..account
            });
            assert!(ledger.shelf(&owner, None).is_err());
            assert!(ledger.check_original(&owner, original.as_bytes()).is_err());
            owner.account.set(account);

            owner.retained.borrow_mut().clear();
            assert!(ledger.check_original(&owner, original.as_bytes()).is_err());
            owner.retain(&original);
            let mut changed = original.as_bytes().to_vec();
            changed.push(b' ');
            assert!(ledger.check_original(&owner, &changed).is_err());
            assert!(
                ledger
                    .check_original(&owner, original.as_bytes())?
                    .is_some()
            );
            Ok(())
        })
        .unwrap();
}

#[test]
fn original_and_exact_closure_survive_reopening_the_prepared_pair() {
    let owner = Fixture::new();
    let local = owner.freeze(DecisionScopeChoice::ThisGoal);
    let first = owner.submit(LedgerHead::empty(), &local, 2_000);
    assert_eq!(first.receipt.outcome, ReceiptOutcome::Excluded);
    assert_eq!(first.before, LedgerHead::empty());
    assert_eq!(first.head.operations, 1);
    let global = owner.freeze(DecisionScopeChoice::AllGoals);
    let second = owner.submit(first.head, &global, 2_001);

    let page = owner
        .read(|rows| adapter::shelf(rows, &owner, None))
        .unwrap();
    assert_eq!(page.rows.len(), 2);
    let original = page
        .rows
        .iter()
        .find(|row| row.scope == DecisionScopeChoice::ThisGoal)
        .unwrap();
    let closure = adapter::freeze_reinstatement(&owner, original).unwrap();
    let closing = owner.submit(second.head, &closure, 2_002);
    assert_eq!(closing.receipt.outcome, ReceiptOutcome::Reinstated);
    assert!(!closing.receipt.decision.active);
    assert_eq!(
        closing.receipt.decision.coverage,
        RemainingCoverage {
            all_goals: true,
            this_goal: false,
        }
    );

    let contents = owner.material();
    owner.review.replace(None);
    let exact = owner
        .read(|rows| adapter::check_original(rows, &owner, local.as_bytes()))
        .unwrap()
        .unwrap();
    assert_eq!(exact.committed_at, date(at(2_000)).unwrap());
    assert_eq!(exact.decision.closure_request(), Some(closure.as_bytes()));
    let history = owner.read(|rows| adapter::history(rows, &owner)).unwrap();
    assert_eq!(history.head, closing.head);
    assert!(history.is_successor_of(second.head, closure.as_bytes()));
    assert!(!history.is_successor_of(second.head, global.as_bytes()));
    assert_eq!(owner.material(), contents);
    let source = SourceId(id(12));
    let employer = EmployerResolution::Verified(VerifiedEmployer {
        employer: EmployerId(id(11)),
        source,
        verification: VerificationId(id(13)),
        _observed_at: at(1_000),
    });
    let policy = owner
        .read(|rows| adapter::with_history(rows, &owner, source, &employer, discovery))
        .unwrap();
    assert_eq!(policy, DiscoveryPolicy::Excluded);

    let facts = adapter::inspect_original(closure.as_bytes(), owner.account.get()).unwrap();
    assert!(facts.closing);
    assert_eq!(facts.scope, DecisionScopeChoice::ThisGoal);
    assert_eq!(facts.company, id(11));
    assert_eq!(facts.cue, "Synthetic Rail Cooperative");
    owner.account.set(Account {
        entry: id(17),
        goal: id(18),
        ..owner.account.get()
    });
    let other_goal = owner
        .read(|rows| adapter::shelf(rows, &owner, None))
        .unwrap();
    assert_eq!(other_goal.rows.len(), 1);
    assert_eq!(other_goal.rows[0].scope, DecisionScopeChoice::AllGoals);
    assert!(adapter::inspect_original(local.as_bytes(), owner.account.get()).is_err());
    let mut noncanonical = global.as_bytes().to_vec();
    noncanonical.push(b' ');
    assert!(adapter::inspect_original(&noncanonical, owner.account.get()).is_err());
    assert!(
        owner
            .read(|rows| adapter::check_original(rows, &owner, local.as_bytes()))
            .is_err()
    );
    assert!(
        owner
            .read(|rows| adapter::check_original(rows, &owner, global.as_bytes()))
            .unwrap()
            .is_some()
    );
    assert_eq!(owner.material(), contents);
}

#[test]
fn prepared_admission_separates_replay_stale_authority_and_original_retention() {
    let owner = Fixture::new();
    let original = owner.freeze(DecisionScopeChoice::ThisGoal);
    let committed = owner.submit(LedgerHead::empty(), &original, 2_000);
    let replay = FrozenRequest::new(original.request.clone()).unwrap();
    let observed = RefCell::new(None);
    let contents = owner.material();
    assert_eq!(
        owner.write(|rows| {
            let receipt = adapter::submit(rows, &owner, committed.head, &replay, || {
                panic!("replaying an exact receipt must not read the clock")
            })?;
            observed.replace(Some(receipt));
            Ok(())
        }),
        PreparedPairResult::CheckOriginal
    );
    let replayed = observed.into_inner().unwrap();
    assert_eq!(replayed.head, committed.head);
    assert_eq!(
        replayed.receipt.committed_at,
        committed.receipt.committed_at
    );
    let persisted = owner
        .read(|rows| adapter::check_original(rows, &owner, replay.as_bytes()))
        .unwrap()
        .unwrap();
    assert_eq!(persisted.committed_at, committed.receipt.committed_at);
    assert_eq!(owner.material(), contents);

    let pending = owner.freeze(DecisionScopeChoice::AllGoals);
    owner.review.replace(Some(pending.as_bytes().to_vec()));
    assert!(matches!(
        owner.write(|rows| adapter::submit(rows, &owner, committed.head, &pending, || at(2_001))),
        PreparedPairResult::RolledBack
    ));
    let pending = owner.freeze(DecisionScopeChoice::AllGoals);
    owner.retain(&pending);
    let initial = owner.account.get();
    assert!(matches!(
        owner.write(
            |rows| adapter::submit(rows, &owner, committed.head, &pending, || {
                owner.account.set(Account {
                    entry: id(44),
                    ..initial
                });
                at(2_002)
            })
        ),
        PreparedPairResult::RolledBack
    ));
    assert!(
        adapter::revalidate(
            &owner,
            initial,
            Some((Intent::RetainedOriginal, pending.as_bytes()))
        )
        .is_err()
    );
    owner.account.set(initial);
    assert!(
        owner
            .read(|rows| adapter::check_original(rows, &owner, pending.as_bytes()))
            .unwrap()
            .is_none()
    );
    assert!(matches!(
        owner.write(|rows| adapter::submit(rows, &owner, committed.head, &pending, || at(2_003))),
        PreparedPairResult::RolledBack
    ));
    assert_eq!(
        owner
            .read(|rows| adapter::history(rows, &owner))
            .unwrap()
            .head,
        committed.head
    );

    let next = owner.freeze(DecisionScopeChoice::AllGoals);
    owner.retain(&next);
    assert!(matches!(
        owner.write(|rows| adapter::submit(rows, &owner, LedgerHead::empty(), &next, || at(2_004))),
        PreparedPairResult::RolledBack
    ));
    assert_eq!(
        owner
            .read(|rows| adapter::history(rows, &owner))
            .unwrap()
            .head,
        committed.head
    );
}

#[test]
fn prepared_history_rejects_receipt_and_schema_corruption_without_repair() {
    for mutate in [
        "UPDATE employer_exclusion_events SET record='{}' WHERE sequence=1",
        "CREATE TABLE employer_exclusion_unknown (value TEXT NOT NULL)",
        "UPDATE employer_exclusion_events SET sequence=3 WHERE sequence=1",
    ] {
        let owner = Fixture::new();
        let local = owner.freeze(DecisionScopeChoice::ThisGoal);
        let first = owner.submit(LedgerHead::empty(), &local, 2_000);
        let global = owner.freeze(DecisionScopeChoice::AllGoals);
        owner.submit(first.head, &global, 2_001);
        assert!(matches!(
            owner.write(|rows| rows.execute(mutate, []).map_err(|_| DecisionUnavailable)),
            PreparedPairResult::CommittedCandidate(_)
        ));
        let contents = owner.material();
        assert!(owner.read(|rows| adapter::history(rows, &owner)).is_err());
        assert!(
            owner
                .read(|rows| adapter::shelf(rows, &owner, None))
                .is_err()
        );
        assert!(
            owner
                .read(|rows| adapter::check_original(rows, &owner, global.as_bytes()))
                .is_err()
        );
        assert_eq!(owner.material(), contents);
    }
}

mod review_coverage;
