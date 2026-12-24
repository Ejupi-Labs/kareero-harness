use super::*;
use rusqlite::OpenFlags;
use std::{
    cell::Cell,
    fs,
    path::{Path, PathBuf},
};
use tempfile::TempDir;

fn id(n: u128) -> Uuid {
    Uuid::from_u128(n)
}
fn at(n: i64) -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(n).unwrap()
}
fn entry(applicant: u128, goal: u128, generation: u128) -> LiveEntry {
    LiveEntry {
        goal: OwnedGoal {
            owner: Owner {
                applicant: ApplicantId(id(applicant)),
                workspace: WorkspaceId(id(applicant + 10)),
            },
            goal: GoalId(id(goal)),
        },
        enrollment: EnrollmentGeneration(id(11)),
        selection: SelectionGeneration(id(generation + 10)),
        entry: EntryGeneration(id(generation)),
    }
}
fn employer(employer: u128, source: u128) -> EmployerResolution {
    EmployerResolution::Verified(VerifiedEmployer {
        employer: EmployerId(id(employer)),
        source: SourceId(id(source)),
        verification: VerificationId(id(source + 100)),
        _observed_at: at(1_000),
    })
}

/// The fixture supplies custody only for the exact opened connection. It is
/// intentionally not proof of the production enrollment or filesystem owner.
struct Guard<'a> {
    original: *mut rusqlite::ffi::sqlite3,
    custody: &'a Cell<Custody>,
    valid: Cell<bool>,
    calls: Cell<usize>,
    revoke_at: Option<usize>,
    review: Option<Request>,
    reference: Option<Request>,
    reference_revoke_at: Option<usize>,
    samples: Vec<Custody>,
}
impl HeldOwner for Guard<'_> {
    fn current(&self, connection: &Connection) -> Option<Custody> {
        let count = self.calls.get() + 1;
        self.calls.set(count);
        if !self.valid.get()
            || self.revoke_at == Some(count)
            || unsafe { connection.handle() } != self.original
        {
            None
        } else {
            Some(
                self.samples
                    .get(count - 1)
                    .copied()
                    .unwrap_or_else(|| self.custody.get()),
            )
        }
    }
    fn holds_review(&self, connection: &Connection, request: &Request) -> bool {
        (unsafe { connection.handle() == self.original }) && self.review.as_ref() == Some(request)
    }
    fn holds_original(&self, connection: &Connection, request: &Request) -> bool {
        (unsafe { connection.handle() == self.original })
            && self.reference.as_ref() == Some(request)
            && self
                .reference_revoke_at
                .is_none_or(|limit| self.calls.get() < limit)
    }
}

struct Fixture {
    root: TempDir,
    path: PathBuf,
    custody: Cell<Custody>,
}
impl Fixture {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("exclusions.sqlite3");
        let connection = Connection::open(&path).unwrap();
        connection
            .execute("CREATE TABLE unrelated (value TEXT NOT NULL)", [])
            .unwrap();
        connection
            .execute(
                "INSERT INTO unrelated VALUES ('preserve synthetic workspace')",
                [],
            )
            .unwrap();
        drop(connection);
        Self {
            root,
            path,
            custody: Cell::new(Custody {
                entry: entry(1, 21, 100),
                lineage: LineageId(id(50)),
                availability: Availability::Fresh,
            }),
        }
    }
    fn guard(&self, connection: &Connection) -> Guard<'_> {
        Guard {
            original: unsafe { connection.handle() },
            custody: &self.custody,
            valid: Cell::new(true),
            calls: Cell::new(0),
            revoke_at: None,
            review: None,
            reference: None,
            reference_revoke_at: None,
            samples: Vec::new(),
        }
    }
    fn original_guard(&self, connection: &Connection, request: &Request) -> Guard<'_> {
        Guard {
            reference: Some(request.clone()),
            ..self.guard(connection)
        }
    }
    fn review_guard(&self, connection: &Connection, request: &Request) -> Guard<'_> {
        Guard {
            review: Some(request.clone()),
            ..self.guard(connection)
        }
    }
    fn open(&self) -> Connection {
        Connection::open_with_flags(&self.path, OpenFlags::SQLITE_OPEN_READ_WRITE).unwrap()
    }
    fn read(&self) -> Connection {
        Connection::open_with_flags(&self.path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap()
    }
    fn request(&self, n: u128, scope: Scope, action: Action) -> Request {
        self.request_for(n, scope, action, 31, 41)
    }
    fn request_for(
        &self,
        n: u128,
        scope: Scope,
        action: Action,
        company: u128,
        source: u128,
    ) -> Request {
        let cue = match (company, source) {
            (31, 43) => "Alder Rail Cooperative, verified alias",
            (31, _) => "Alder Rail Cooperative",
            (32, _) => "Alder Care Association",
            _ => "Synthetic verified organization",
        };
        Request::review(
            RequestId(id(n)),
            self.custody.get(),
            &employer(company, source),
            SourceId(id(source)),
            cue,
            scope,
            action,
        )
        .unwrap()
    }
    fn goal(&self) -> Scope {
        Scope::Goal(self.custody.get().entry.goal.goal)
    }
    fn establish(&self) {
        self.custody.set(Custody {
            availability: Availability::Established,
            ..self.custody.get()
        });
    }
    fn reenter(&self, goal: u128, generation: u128) {
        self.custody.set(Custody {
            entry: entry(1, goal, generation),
            ..self.custody.get()
        });
    }
    fn submit(&self, request: &Request, date: i64) -> Recovery {
        let mut connection = self.open();
        let guard = self.review_guard(&connection, request);
        let result = submit(&mut connection, &guard, request, || at(date)).unwrap();
        drop(connection);
        self.establish();
        recorded(result)
    }
    fn check(&self, request: &Request) -> Result<Check> {
        let before = material(self.root.path());
        let mut connection = self.read();
        let guard = self.original_guard(&connection, request);
        let changes = connection.total_changes();
        let result = check_original(&mut connection, &guard, request);
        assert_eq!(connection.total_changes(), changes);
        assert!(connection.is_readonly(MAIN_DB).unwrap());
        drop(connection);
        assert_eq!(material(self.root.path()), before);
        result
    }
    fn policy<T>(
        &self,
        source: u128,
        company: u128,
        read: impl FnOnce(&CurrentEvidence<'_>) -> T,
    ) -> Result<T> {
        let before = material(self.root.path());
        let mut connection = self.read();
        let guard = self.guard(&connection);
        let changes = connection.total_changes();
        let result = with_history(
            &mut connection,
            &guard,
            SourceId(id(source)),
            &employer(company, source),
            read,
        );
        assert_eq!(connection.total_changes(), changes);
        drop(connection);
        assert_eq!(material(self.root.path()), before);
        result
    }
}

fn material(root: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut files = fs::read_dir(root)
        .unwrap()
        .map(|item| {
            let path = item.unwrap().path();
            let bytes = fs::read(&path).unwrap();
            (path, bytes)
        })
        .collect::<Vec<_>>();
    files.sort();
    files
}
fn recorded(check: Check) -> Recovery {
    let Check::Recorded(recovery) = check else {
        panic!("expected original outcome")
    };
    *recovery
}
fn decision(recovery: &Recovery) -> DecisionId {
    recovery.original.outcome.decision()
}

#[test]
fn lost_original_reply_recovers_immutable_open_and_close_after_successor() {
    let f = Fixture::new();
    let opening = f.request(201, f.goal(), Action::Open);
    assert_eq!(f.check(&opening).unwrap(), Check::Unconfirmed);
    assert!(f.policy(41, 31, discovery).is_err());
    let first = f.submit(&opening, 2_000);
    let id = decision(&first);
    assert_eq!(first.original.outcome, Outcome::Opened(id));
    let duplicate = f.request(202, f.goal(), Action::Open);
    let already = f.submit(&duplicate, 2_001);
    assert_eq!(already.original.outcome, Outcome::AlreadyExcluded(id));
    assert_eq!(already.original.revision, first.original.revision);
    let closing = f.request_for(203, f.goal(), Action::Close(id), 31, 42);
    let closed = f.submit(&closing, 2_002);
    assert_eq!(closed.original.outcome, Outcome::Reinstated(id));
    assert_eq!(closed.decision.original, first.original);
    let successor = f.request_for(204, f.goal(), Action::Open, 31, 42);
    let next = f.submit(&successor, 2_003);
    assert_ne!(decision(&next), id);
    let stale = f.request(205, f.goal(), Action::Close(id));
    assert_eq!(
        f.submit(&stale, 2_004).original.outcome,
        Outcome::Superseded(id)
    );
    let bytes = material(f.root.path());
    for request in [&opening, &duplicate, &closing, &stale] {
        let before = f.check(request).unwrap();
        let replay = f.submit(request, 5_000);
        assert_eq!(Check::Recorded(Box::new(replay)), before);
        assert_eq!(material(f.root.path()), bytes);
    }
    let mut altered = opening.clone();
    altered.evidence.cue.push('!');
    let mut writer = f.open();
    let guard = f.review_guard(&writer, &opening);
    assert_eq!(
        submit(&mut writer, &guard, &altered, || at(6_000)),
        Err(Unavailable)
    );
    // Even an erroneously supplied second review with the same request ID
    // cannot replace an already committed frozen receipt.
    let guard = f.review_guard(&writer, &altered);
    assert_eq!(
        submit(&mut writer, &guard, &altered, || at(6_000)),
        Err(Unavailable)
    );
    drop(writer);
    assert_eq!(f.check(&altered), Err(Unavailable));
    assert_eq!(material(f.root.path()), bytes);
    f.reenter(21, 101);
    let read = recorded(f.check(&opening).unwrap());
    assert_eq!(read.original, first.original);
    assert_eq!(read.decision.closure.as_ref(), Some(&closed.original));
    assert!(read.currently_excluded);
    assert_eq!(
        recorded(f.check(&closing).unwrap()).original,
        closed.original
    );
    assert_eq!(
        recorded(f.check(&successor).unwrap()).decision.original,
        next.original
    );
    let mut writer = f.open();
    let guard = f.review_guard(&writer, &opening);
    assert_eq!(
        submit(&mut writer, &guard, &opening, || at(7_000)),
        Err(Unavailable)
    );
    drop(writer);
    assert_eq!(material(f.root.path()), bytes);
}

#[test]
fn real_second_connection_uncertain_open_and_close_rollback_and_competing_winner() {
    let f = Fixture::new();
    let warmup = f.request_for(200, f.goal(), Action::Open, 32, 42);
    f.submit(&warmup, 1_900);
    let opening = f.request(201, f.goal(), Action::Open);
    let second = f.request(202, f.goal(), Action::Open);
    let mut writer = f.open();
    let transaction = writer
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .unwrap();
    assert!(matches!(
        admit(&transaction, f.custody.get(), &opening, || at(2_000)).unwrap(),
        Check::Recorded(_)
    ));
    assert_eq!(f.check(&opening).unwrap(), Check::Unconfirmed);
    let mut competing = f.open();
    let guard = f.review_guard(&competing, &second);
    assert_eq!(
        submit(&mut competing, &guard, &second, || at(2_001)),
        Err(Unavailable)
    );
    drop(competing);
    transaction.rollback().unwrap();
    assert_eq!(f.check(&opening).unwrap(), Check::Unconfirmed);
    let winner = f.submit(&second, 2_002);
    let id = decision(&winner);
    assert_eq!(winner.original.revision, Revision(2));
    assert_eq!(f.check(&opening).unwrap(), Check::Unconfirmed);
    let closing = f.request(203, f.goal(), Action::Close(id));
    let later = f.request(204, f.goal(), Action::Close(id));
    let transaction = writer
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .unwrap();
    admit(&transaction, f.custody.get(), &closing, || at(2_003)).unwrap();
    assert_eq!(f.check(&closing).unwrap(), Check::Unconfirmed);
    let mut competing = f.open();
    let guard = f.review_guard(&competing, &later);
    assert_eq!(
        submit(&mut competing, &guard, &later, || at(2_004)),
        Err(Unavailable)
    );
    drop(competing);
    transaction.rollback().unwrap();
    let closed = f.submit(&later, 2_005);
    assert_eq!(closed.original.revision, Revision(3));
    assert_eq!(f.check(&closing).unwrap(), Check::Unconfirmed);
    assert_eq!(f.policy(41, 31, discovery).unwrap(), DiscoveryPolicy::Clear);
}

#[test]
fn overlap_history_survives_both_closure_orders_and_isolates_goals_and_namesakes() {
    for applicant_first in [false, true] {
        let f = Fixture::new();
        let warmup = f.request_for(200, f.goal(), Action::Open, 32, 42);
        f.submit(&warmup, 1_900);
        let original = OriginalProposal {
            proposal: ProposalId(id(501)),
            authorization: AuthorizationId(id(502)),
            target: Target {
                goal: f.custody.get().entry.goal,
                employer: EmployerId(id(31)),
                source: SourceId(id(41)),
            },
        };
        let authorization = FreshAuthorization {
            original,
            entry: f.custody.get().entry,
        };
        let old_stamp = f
            .policy(41, 31, |evidence| stamp(authorization, evidence))
            .unwrap()
            .unwrap();
        let scoped = f.request(201, f.goal(), Action::Open);
        let applicant = f.request(202, Scope::ApplicantWide, Action::Open);
        let scoped_id = decision(&f.submit(&scoped, 2_000));
        let applicant_id = decision(&f.submit(&applicant, 2_001));
        assert_eq!(
            f.policy(41, 31, |evidence| queued(
                &original,
                Some(&old_stamp),
                evidence
            ))
            .unwrap(),
            ProposalPolicy::Excluded
        );
        f.reenter(22, 110);
        assert!(f.check(&scoped).is_err());
        assert!(recorded(f.check(&applicant).unwrap()).currently_excluded);
        assert_eq!(
            f.policy(41, 31, discovery).unwrap(),
            DiscoveryPolicy::Excluded
        );
        f.reenter(23, 120);
        assert!(recorded(f.check(&applicant).unwrap()).currently_excluded);
        // Reopening the exact former goal does not restore the old review.
        f.reenter(21, 130);
        let close_scoped = f.request(203, f.goal(), Action::Close(scoped_id));
        let close_applicant = f.request(204, Scope::ApplicantWide, Action::Close(applicant_id));
        let first = if applicant_first {
            &close_applicant
        } else {
            &close_scoped
        };
        let second = if applicant_first {
            &close_scoped
        } else {
            &close_applicant
        };
        f.submit(first, 2_002);
        assert_eq!(
            f.policy(41, 31, discovery).unwrap(),
            DiscoveryPolicy::Excluded
        );
        f.submit(second, 2_003);
        assert_eq!(f.policy(41, 31, discovery).unwrap(), DiscoveryPolicy::Clear);
        assert_eq!(
            f.policy(41, 31, |evidence| queued(
                &original,
                Some(&old_stamp),
                evidence
            ))
            .unwrap(),
            ProposalPolicy::FreshProposalRequired
        );
        assert_eq!(
            f.policy(42, 32, discovery).unwrap(),
            DiscoveryPolicy::Excluded
        );
        let fresh = OriginalProposal {
            proposal: ProposalId(id(503)),
            authorization: AuthorizationId(id(504)),
            ..original
        };
        let stamp = f
            .policy(41, 31, |evidence| {
                stamp(
                    FreshAuthorization {
                        original: fresh,
                        entry: f.custody.get().entry,
                    },
                    evidence,
                )
            })
            .unwrap()
            .unwrap();
        assert_eq!(stamp.revision, Revision(5));
        assert_eq!(
            f.policy(41, 31, |evidence| queued(&fresh, Some(&stamp), evidence))
                .unwrap(),
            ProposalPolicy::Clear
        );
        assert_eq!(f.policy(41, 31, discovery).unwrap(), DiscoveryPolicy::Clear);
        assert_eq!(
            recorded(f.check(&scoped).unwrap())
                .decision
                .interval()
                .closed(),
            Some(if applicant_first {
                Revision(5)
            } else {
                Revision(4)
            })
        );
        assert_eq!(
            recorded(f.check(&applicant).unwrap())
                .decision
                .interval()
                .closed(),
            Some(if applicant_first {
                Revision(4)
            } else {
                Revision(5)
            })
        );
        let before = material(f.root.path());
        let output = closed_policy_child(&f, &scoped, old_stamp, applicant_first);
        assert!(output.status.success(), "{output:?}");
        assert_eq!(material(f.root.path()), before);
    }
}

#[test]
fn owner_scope_lineage_and_identity_refuse_without_repair() {
    let f = Fixture::new();
    let action = f.request(201, f.goal(), Action::Open);
    let original = f.submit(&action, 2_000);
    let alias = f.request_for(202, f.goal(), Action::Open, 31, 43);
    let observed = f.submit(&alias, 2_001);
    assert_eq!(
        observed.decision.original.request.evidence,
        original.original.request.evidence
    );
    assert_ne!(
        observed.original.request.evidence,
        original.original.request.evidence
    );
    let unknown = f.request(204, f.goal(), Action::Close(DecisionId(id(999))));
    let before = material(f.root.path());
    let mut writer = f.open();
    let guard = f.review_guard(&writer, &unknown);
    assert_eq!(
        submit(&mut writer, &guard, &unknown, || at(2_002)),
        Err(Unavailable)
    );
    assert!(check_original(&mut writer, &guard, &action).is_err());
    assert!(
        with_history(
            &mut writer,
            &guard,
            SourceId(id(41)),
            &employer(31, 41),
            discovery
        )
        .is_err()
    );
    drop(writer);
    let custody = f.custody.get();
    for supplied in [
        Custody {
            entry: entry(2, 21, 100),
            ..custody
        },
        Custody {
            lineage: LineageId(id(51)),
            ..custody
        },
        Custody {
            availability: Availability::Fresh,
            ..custody
        },
    ] {
        f.custody.set(supplied);
        assert!(f.check(&action).is_err());
        assert!(f.policy(41, 31, discovery).is_err());
    }
    f.custody.set(custody);
    assert_eq!(material(f.root.path()), before);
    assert!(
        Request::review(
            RequestId(id(210)),
            custody,
            &EmployerResolution::Unconfirmed,
            SourceId(id(41)),
            "cue",
            f.goal(),
            Action::Open
        )
        .is_err()
    );
    assert!(
        Request::review(
            RequestId(id(210)),
            custody,
            &EmployerResolution::Unavailable,
            SourceId(id(41)),
            "cue",
            f.goal(),
            Action::Open
        )
        .is_err()
    );
    assert!(
        Request::review(
            RequestId(id(210)),
            custody,
            &employer(31, 41),
            SourceId(id(41)),
            "cue",
            Scope::Goal(GoalId(id(22))),
            Action::Open
        )
        .is_err()
    );
    let other = Fixture::new();
    other.custody.set(Custody {
        entry: entry(2, 21, 100),
        lineage: LineageId(id(51)),
        ..other.custody.get()
    });
    let request = other.request(201, other.goal(), Action::Open);
    other.submit(&request, 3_000);
    assert!(other.check(&action).is_err());
    assert!(f.check(&request).is_err());
    assert_eq!(material(f.root.path()), before);
}

#[test]
fn live_guard_revocation_before_commit_and_after_commit_are_distinct() {
    let f = Fixture::new();
    let request = f.request(201, f.goal(), Action::Open);
    let before = material(f.root.path());
    let mut writer = f.open();
    let mut guard = f.review_guard(&writer, &request);
    guard.revoke_at = Some(3);
    assert_eq!(
        submit(&mut writer, &guard, &request, || at(2_000)),
        Err(Unavailable)
    );
    drop(writer);
    assert_eq!(material(f.root.path()), before);
    assert_eq!(f.check(&request).unwrap(), Check::Unconfirmed);
    let mut writer = f.open();
    let mut guard = f.review_guard(&writer, &request);
    guard.revoke_at = Some(4);
    assert_eq!(
        submit(&mut writer, &guard, &request, || at(2_001)),
        Err(Unavailable)
    );
    drop(writer);
    f.establish();
    let original = recorded(f.check(&request).unwrap());
    assert_eq!(original.original.committed_at, date(at(2_001)).unwrap());
    let before = material(f.root.path());
    f.reenter(22, 101);
    f.reenter(21, 102);
    let mut writer = f.open();
    let guard = f.review_guard(&writer, &request);
    assert_eq!(
        submit(&mut writer, &guard, &request, || at(3_000)),
        Err(Unavailable)
    );
    drop(writer);
    assert_eq!(recorded(f.check(&request).unwrap()), original);
    assert_eq!(material(f.root.path()), before);
}

#[test]
fn compatible_unrelated_state_survives_and_damaged_or_unsupported_policy_never_clears() {
    for fault in [
        "UPDATE employer_exclusion_meta SET version=99",
        "DELETE FROM employer_exclusion_meta",
        "DROP TABLE employer_exclusion_events",
        "DELETE FROM employer_exclusion_events WHERE sequence=1",
        "UPDATE employer_exclusion_meta SET revision=0",
        "UPDATE employer_exclusion_events SET decision='00000000-0000-0000-0000-000000000000' WHERE sequence=1",
        "UPDATE employer_exclusion_events SET outcome='already' WHERE sequence=1",
        "UPDATE employer_exclusion_events SET fact_digest=zeroblob(32) WHERE sequence=1",
        "UPDATE employer_exclusion_events SET receipt_digest=zeroblob(32) WHERE sequence=1",
        "CREATE TRIGGER employer_exclusion_extra AFTER INSERT ON employer_exclusion_events BEGIN SELECT 1; END",
    ] {
        let f = Fixture::new();
        let action = f.request(201, f.goal(), Action::Open);
        f.submit(&action, 2_000);
        let db = f.open();
        assert_eq!(
            db.query_row("SELECT value FROM unrelated", [], |row| row
                .get::<_, String>(0))
                .unwrap(),
            "preserve synthetic workspace"
        );
        db.execute_batch(fault).unwrap();
        drop(db);
        let before = material(f.root.path());
        assert!(f.check(&action).is_err());
        assert!(f.policy(41, 31, discovery).is_err());
        let request = f.request(202, f.goal(), Action::Open);
        let mut writer = f.open();
        let guard = f.review_guard(&writer, &request);
        assert_eq!(
            submit(&mut writer, &guard, &request, || at(2_001)),
            Err(Unavailable)
        );
        drop(writer);
        assert_eq!(material(f.root.path()), before);
    }
}

#[test]
fn combined_history_retains_exact_coverage_at_and_beyond_the_interval_limit() {
    let f = Fixture::new();
    let mut writer = f.open();
    let transaction = writer
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .unwrap();
    let initial = f.custody.get();
    initialize(&transaction, initial).unwrap();
    let mut ledger = Ledger::default();
    for number in 0..MAX_INTERVALS - 1 {
        let scope = if number % 2 == 0 {
            Scope::ApplicantWide
        } else {
            f.goal()
        };
        let request = f.request(10_000 + 2 * number as u128, scope, Action::Open);
        append(&transaction, &mut ledger, initial, &request, || at(3_000)).unwrap();
        let id = ledger.active[&request.decision_scope()];
        let closure = f.request(10_001 + 2 * number as u128, scope, Action::Close(id));
        append(&transaction, &mut ledger, initial, &closure, || at(3_001)).unwrap();
    }
    transaction.commit().unwrap();
    drop(writer);
    f.establish();

    let coverage = || {
        f.policy(41, 31, |evidence| {
            let history = evidence.history.unwrap();
            let policy = *evidence.policy.unwrap();
            let scope = DecisionScope {
                owner: policy.entry.goal.owner,
                employer: EmployerId(id(31)),
                scope: Scope::ApplicantWide,
            };
            let applicant = covered(&history.applicant, &policy, scope).unwrap();
            let goal = covered(
                &history.goal,
                &policy,
                DecisionScope {
                    scope: f.goal(),
                    ..scope
                },
            )
            .unwrap();
            (applicant.to_vec(), goal.to_vec(), policy)
        })
        .unwrap()
    };
    let (a, g, policy) = coverage();
    assert_eq!((a.len(), g.len()), (128, 127));
    assert_eq!((policy.floor, policy.current), (Revision(0), Revision(510)));
    let first = a[0];
    assert_eq!(
        (first.opened, first.closed()),
        (Revision(1), Some(Revision(2)))
    );

    let next = f.request(20_000, f.goal(), Action::Open);
    let next_id = decision(&f.submit(&next, 4_000));
    f.submit(&f.request(20_001, f.goal(), Action::Close(next_id)), 4_001);
    let (a, g, policy) = coverage();
    assert_eq!((a.len(), g.len()), (128, 128));
    assert_eq!((policy.floor, policy.current), (Revision(0), Revision(512)));
    assert_eq!(f.policy(41, 31, discovery).unwrap(), DiscoveryPolicy::Clear);

    let opening = f.request(20_002, f.goal(), Action::Open);
    let result = f.submit(&opening, 4_002);
    assert_eq!(result.original.revision, Revision(513));
    let active = decision(&result);
    let (applicant, goal, policy) = coverage();
    assert_eq!((policy.floor, policy.current), (Revision(2), Revision(513)));
    assert_eq!(applicant, a[1..]);
    assert_eq!(goal[..g.len()], g);
    assert_eq!(
        goal.last().unwrap(),
        &Interval {
            decision: active,
            scope: opening.decision_scope(),
            opened: Revision(513),
            closure: None,
        }
    );
    assert_eq!(
        f.policy(41, 31, discovery).unwrap(),
        DiscoveryPolicy::Excluded
    );
    assert!(recorded(f.check(&opening).unwrap()).currently_excluded);
    let original_request = f.request(10_000, Scope::ApplicantWide, Action::Open);
    assert_eq!(
        recorded(f.check(&original_request).unwrap())
            .decision
            .interval(),
        first
    );
    assert_eq!(f.policy(42, 32, discovery).unwrap(), DiscoveryPolicy::Clear);

    f.submit(&f.request(20_003, f.goal(), Action::Close(active)), 4_003);
    let (applicant, goal, policy) = coverage();
    assert_eq!((policy.floor, policy.current), (Revision(2), Revision(514)));
    assert_eq!(applicant, a[1..]);
    assert_eq!(goal.last().unwrap().closed(), Some(Revision(514)));
    assert_eq!(f.policy(41, 31, discovery).unwrap(), DiscoveryPolicy::Clear);
    let original = OriginalProposal {
        proposal: ProposalId(id(501)),
        authorization: AuthorizationId(id(502)),
        target: Target {
            goal: f.custody.get().entry.goal,
            employer: EmployerId(id(31)),
            source: SourceId(id(41)),
        },
    };
    let lineage = f.custody.get().lineage;
    for (revision, expected) in [
        (Revision(1), ProposalPolicy::Held),
        (Revision(2), ProposalPolicy::FreshProposalRequired),
        (Revision(3), ProposalPolicy::Held),
        (Revision(4), ProposalPolicy::FreshProposalRequired),
    ] {
        let previous = ProposalStamp {
            original,
            lineage,
            revision,
        };
        assert_eq!(
            f.policy(41, 31, |evidence| queued(
                &original,
                Some(&previous),
                evidence
            ))
            .unwrap(),
            expected
        );
    }
    f.policy(41, 31, |evidence| {
        let new_original = OriginalProposal {
            proposal: ProposalId(id(503)),
            authorization: AuthorizationId(id(504)),
            ..original
        };
        let fresh = stamp(
            FreshAuthorization {
                original: new_original,
                entry: f.custody.get().entry,
            },
            evidence,
        )
        .unwrap();
        assert_eq!(fresh.revision, Revision(514));
        assert_eq!(
            queued(&new_original, Some(&fresh), evidence),
            ProposalPolicy::Clear
        );
    })
    .unwrap();
}

mod capacity;

const CHILD_MODE: &str = "EMPLOYER_DECISION_CHILD_MODE";
const CHILD_PATH: &str = "EMPLOYER_DECISION_CHILD_PATH";
const CHILD_REQUEST: &str = "EMPLOYER_DECISION_CHILD_REQUEST";

fn child(
    f: &Fixture,
    mode: &str,
    request: &Request,
    expected: Option<&Recovery>,
) -> std::process::Output {
    let module = module_path!().split_once("::").unwrap().1;
    let mut command = std::process::Command::new(std::env::current_exe().unwrap());
    command
        .args([
            "--exact",
            &format!("{module}::employer_decision_process_child"),
            "--nocapture",
        ])
        .env(CHILD_MODE, mode)
        .env(CHILD_PATH, &f.path)
        .env(CHILD_REQUEST, serde_json::to_string(request).unwrap());
    if let Some(expected) = expected {
        command
            .env(
                "EMPLOYER_DECISION_CHILD_EXPECTED",
                encode(&expected.original).unwrap(),
            )
            .env(
                "EMPLOYER_DECISION_CHILD_OPENING",
                encode(&expected.decision.original).unwrap(),
            )
            .env(
                "EMPLOYER_DECISION_CHILD_CLOSURE",
                expected
                    .decision
                    .closure
                    .as_ref()
                    .map(encode)
                    .transpose()
                    .unwrap()
                    .unwrap_or_default(),
            )
            .env(
                "EMPLOYER_DECISION_CHILD_APPLICABLE",
                if expected.currently_excluded {
                    "1"
                } else {
                    "0"
                },
            );
    }
    let output = command.output().unwrap();
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("running 1 test"),
        "{output:?}"
    );
    output
}

fn closed_policy_child(
    f: &Fixture,
    original: &Request,
    stamp: ProposalStamp,
    applicant_first: bool,
) -> std::process::Output {
    let module = module_path!().split_once("::").unwrap().1;
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            &format!("{module}::employer_decision_process_child"),
            "--nocapture",
        ])
        .env(CHILD_MODE, "closed_policy")
        .env(CHILD_PATH, &f.path)
        .env(CHILD_REQUEST, serde_json::to_string(original).unwrap())
        .env(
            "EMPLOYER_DECISION_CHILD_STAMP",
            serde_json::to_string(&stamp).unwrap(),
        )
        .env(
            "EMPLOYER_DECISION_CHILD_APPLICANT_FIRST",
            if applicant_first { "1" } else { "0" },
        )
        .output()
        .unwrap();
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("running 1 test"),
        "{output:?}"
    );
    output
}

#[test]
fn employer_decision_process_child() {
    let Ok(mode) = std::env::var(CHILD_MODE) else {
        return;
    };
    let path = PathBuf::from(std::env::var_os(CHILD_PATH).unwrap());
    let request: Request = serde_json::from_str(&std::env::var(CHILD_REQUEST).unwrap()).unwrap();
    let mut custody = Custody {
        entry: request.entry,
        lineage: request.lineage,
        availability: Availability::Established,
    };
    let root = path.parent().unwrap();
    if mode == "closed_policy" {
        custody.entry.entry = EntryGeneration(id(900_001));
        custody.entry.selection = SelectionGeneration(id(900_002));
        let custody = Cell::new(custody);
        let before = material(root);
        let old_json = std::env::var("EMPLOYER_DECISION_CHILD_STAMP").unwrap();
        let old: ProposalStamp = serde_json::from_str(&old_json).unwrap();
        let applicant_first =
            std::env::var("EMPLOYER_DECISION_CHILD_APPLICANT_FIRST").unwrap() == "1";
        let mut connection =
            Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        let guard = Guard {
            original: unsafe { connection.handle() },
            custody: &custody,
            valid: Cell::new(true),
            calls: Cell::new(0),
            revoke_at: None,
            review: None,
            reference: None,
            reference_revoke_at: None,
            samples: Vec::new(),
        };
        with_history(
            &mut connection,
            &guard,
            SourceId(id(41)),
            &employer(31, 41),
            |evidence| {
                let policy = evidence.policy.unwrap();
                assert_eq!(policy.entry, custody.get().entry);
                assert_eq!(policy.lineage, old.lineage);
                assert_eq!(policy.floor, Revision(0));
                assert_eq!(policy.current, Revision(5));
                assert_eq!(old.revision, Revision(1));
                let history = evidence.history.unwrap();
                for (coverage, scope, opened, closed) in [
                    (
                        &history.applicant,
                        Scope::ApplicantWide,
                        Revision(3),
                        Revision(if applicant_first { 4 } else { 5 }),
                    ),
                    (
                        &history.goal,
                        Scope::Goal(custody.get().entry.goal.goal),
                        Revision(2),
                        Revision(if applicant_first { 5 } else { 4 }),
                    ),
                ] {
                    let expected = DecisionScope {
                        owner: custody.get().entry.goal.owner,
                        employer: EmployerId(id(31)),
                        scope,
                    };
                    let intervals =
                        covered(coverage, policy, expected).expect("complete original scope");
                    assert_eq!(intervals.len(), 1);
                    assert_eq!(intervals[0].opened, opened);
                    assert_eq!(intervals[0].closed(), Some(closed));
                }
                assert_eq!(
                    queued(&old.original, Some(&old), evidence),
                    ProposalPolicy::FreshProposalRequired
                );
                let fresh = OriginalProposal {
                    proposal: ProposalId(id(900_003)),
                    authorization: AuthorizationId(id(900_004)),
                    ..old.original
                };
                let fresh_stamp = stamp(
                    FreshAuthorization {
                        original: fresh,
                        entry: custody.get().entry,
                    },
                    evidence,
                )
                .unwrap();
                assert_eq!(fresh_stamp.revision, Revision(5));
                assert_eq!(
                    queued(&fresh, Some(&fresh_stamp), evidence),
                    ProposalPolicy::Clear
                );
                assert_eq!(
                    queued(&old.original, Some(&old), evidence),
                    ProposalPolicy::FreshProposalRequired
                );
                assert_eq!(serde_json::to_string(&old).unwrap(), old_json);
            },
        )
        .unwrap();
        assert_eq!(connection.total_changes(), 0);
        drop(connection);
        assert_eq!(material(root), before);
        return;
    }
    if mode == "passive" {
        custody.entry.entry = EntryGeneration(id(900_001));
        custody.entry.selection = SelectionGeneration(id(900_002));
        let custody = Cell::new(custody);
        let before = material(root);
        let mut connection =
            Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        let guard = Guard {
            original: unsafe { connection.handle() },
            custody: &custody,
            valid: Cell::new(true),
            calls: Cell::new(0),
            revoke_at: None,
            review: None,
            reference: Some(request.clone()),
            reference_revoke_at: None,
            samples: Vec::new(),
        };
        let result = recorded(check_original(&mut connection, &guard, &request).unwrap());
        assert_eq!(
            encode(&result.original).unwrap(),
            std::env::var("EMPLOYER_DECISION_CHILD_EXPECTED").unwrap()
        );
        assert_eq!(
            encode(&result.decision.original).unwrap(),
            std::env::var("EMPLOYER_DECISION_CHILD_OPENING").unwrap()
        );
        assert_eq!(
            result
                .decision
                .closure
                .as_ref()
                .map(encode)
                .transpose()
                .unwrap()
                .unwrap_or_default(),
            std::env::var("EMPLOYER_DECISION_CHILD_CLOSURE").unwrap()
        );
        assert_eq!(
            result.currently_excluded,
            std::env::var("EMPLOYER_DECISION_CHILD_APPLICABLE").unwrap() == "1"
        );
        assert_eq!(connection.total_changes(), 0);
        drop(connection);
        assert_eq!(material(root), before);
        return;
    }
    let mut connection =
        Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_WRITE).unwrap();
    let custody = Cell::new(custody);
    let guard = Guard {
        original: unsafe { connection.handle() },
        custody: &custody,
        valid: Cell::new(true),
        calls: Cell::new(0),
        revoke_at: None,
        review: Some(request.clone()),
        reference: None,
        reference_revoke_at: None,
        samples: Vec::new(),
    };
    if mode == "committed" {
        // Deliberately discard the actual committed response and terminate.
        assert!(matches!(
            submit(&mut connection, &guard, &request, || at(4_000)).unwrap(),
            Check::Recorded(_)
        ));
        println!("committed original; reply deliberately lost");
        std::process::exit(85);
    }
    assert_eq!(mode, "interrupted");
    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .unwrap();
    assert!(matches!(
        admit(&transaction, custody.get(), &request, || at(4_000)).unwrap(),
        Check::Recorded(_)
    ));
    transaction.cache_flush().unwrap();
    println!("uncommitted original; interrupted after cache flush");
    std::process::exit(86);
}

#[test]
fn fresh_process_recovers_commits_with_lost_replies_and_preserves_uncommitted_originals() {
    let f = Fixture::new();
    let warmup = f.request_for(200, f.goal(), Action::Open, 32, 42);
    f.submit(&warmup, 1_900);
    let opening = f.request(201, f.goal(), Action::Open);
    let output = child(&f, "committed", &opening, None);
    assert_eq!(output.status.code(), Some(85), "{output:?}");
    let original = recorded(f.check(&opening).unwrap());
    assert_eq!(original.original.committed_at, date(at(4_000)).unwrap());
    let closing = f.request(202, f.goal(), Action::Close(decision(&original)));
    let output = child(&f, "committed", &closing, None);
    assert_eq!(output.status.code(), Some(85), "{output:?}");
    let successor = f.request(203, f.goal(), Action::Open);
    let next = f.submit(&successor, 4_001);
    for request in [&opening, &closing] {
        let expected = recorded(f.check(request).unwrap());
        let before = material(f.root.path());
        let output = child(&f, "passive", request, Some(&expected));
        assert!(output.status.success(), "{output:?}");
        assert_eq!(material(f.root.path()), before);
    }
    for request in [
        f.request(204, f.goal(), Action::Close(decision(&next))),
        f.request(205, Scope::ApplicantWide, Action::Open),
    ] {
        let before = material(f.root.path());
        let output = child(&f, "interrupted", &request, None);
        assert_eq!(output.status.code(), Some(86), "{output:?}");
        let interrupted = material(f.root.path());
        assert!(
            interrupted
                .iter()
                .any(|(path, _)| path.extension().is_some_and(|ext| ext == "sqlite3-journal"))
        );
        let pending = f.check(&request);
        assert!(matches!(pending, Err(Unavailable) | Ok(Check::Unconfirmed)));
        assert_eq!(material(f.root.path()), interrupted);
        // Only the test's independent owner now opens the synthetic original to
        // permit ordinary SQLite recovery. The passive component never does so.
        let owner_recovery = f.open();
        assert_eq!(
            owner_recovery
                .query_row(
                    "SELECT count(*) FROM employer_exclusion_events",
                    [],
                    |row| row.get::<_, i64>(0)
                )
                .unwrap(),
            4
        );
        drop(owner_recovery);
        assert_eq!(material(f.root.path()), before);
        assert_eq!(f.check(&request).unwrap(), Check::Unconfirmed);
        assert_eq!(
            recorded(f.check(&successor).unwrap()).decision.original,
            next.original
        );
    }
}

#[test]
fn second_connection_refuses_during_writer_then_observes_committed_original() {
    let f = Fixture::new();
    f.submit(&f.request_for(200, f.goal(), Action::Open, 32, 42), 1_900);
    let first = f.request(201, f.goal(), Action::Open);
    let second = f.request(202, f.goal(), Action::Open);
    let mut first_connection = f.open();
    let mut second_connection = f.open();
    let first_transaction = first_connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .unwrap();
    let opened =
        recorded(admit(&first_transaction, f.custody.get(), &first, || at(2_000)).unwrap());
    let guard = f.review_guard(&second_connection, &second);
    assert_eq!(
        submit(&mut second_connection, &guard, &second, || at(2_001)),
        Err(Unavailable)
    );
    assert_eq!(f.check(&second).unwrap(), Check::Unconfirmed);
    first_transaction.commit().unwrap();
    let observed = recorded(submit(&mut second_connection, &guard, &second, || at(2_001)).unwrap());
    let id = decision(&opened);
    assert_eq!(observed.original.outcome, Outcome::AlreadyExcluded(id));
    assert_eq!(observed.original.revision, opened.original.revision);
    let close = f.request(203, f.goal(), Action::Close(id));
    let competing_close = f.request(204, f.goal(), Action::Close(id));
    let transaction = first_connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .unwrap();
    let closed = recorded(admit(&transaction, f.custody.get(), &close, || at(2_002)).unwrap());
    let guard = f.review_guard(&second_connection, &competing_close);
    assert_eq!(
        submit(&mut second_connection, &guard, &competing_close, || at(
            2_003
        )),
        Err(Unavailable)
    );
    assert_eq!(f.check(&competing_close).unwrap(), Check::Unconfirmed);
    transaction.commit().unwrap();
    let observed = recorded(
        submit(&mut second_connection, &guard, &competing_close, || {
            at(2_003)
        })
        .unwrap(),
    );
    assert_eq!(observed.original.outcome, Outcome::Superseded(id));
    assert_eq!(observed.original.revision, closed.original.revision);
    assert_eq!(
        recorded(f.check(&second).unwrap())
            .decision
            .closure
            .as_ref(),
        Some(&closed.original)
    );
}

#[test]
fn exact_recovery_reads_only_related_receipts_and_history_reads_compact_facts() {
    let f = Fixture::new();
    let unrelated = f.request_for(200, f.goal(), Action::Open, 32, 42);
    f.submit(&unrelated, 1_900);
    let opening = f.request(201, f.goal(), Action::Open);
    let first = f.submit(&opening, 2_000);
    let closing = f.request(202, f.goal(), Action::Close(decision(&first)));
    f.submit(&closing, 2_001);
    let same_scope = f.request(203, f.goal(), Action::Open);
    f.submit(&same_scope, 2_002);
    let distinct = f.request(204, f.goal(), Action::Open);
    f.submit(&distinct, 2_003);
    let original = f.check(&opening).unwrap();
    let db = f.open();
    for poison in [&unrelated, &same_scope, &distinct] {
        assert_eq!(
            db.execute(
                "UPDATE employer_exclusion_events SET record='{}' WHERE request=?1",
                [poison.id.0.to_string()]
            )
            .unwrap(),
            1
        );
    }
    drop(db);
    let before = material(f.root.path());
    assert_eq!(f.check(&opening).unwrap(), original);
    assert!(matches!(f.check(&closing).unwrap(), Check::Recorded(_)));
    for poison in [&unrelated, &same_scope, &distinct] {
        assert!(f.check(poison).is_err());
    }
    assert_eq!(
        f.policy(41, 31, discovery).unwrap(),
        DiscoveryPolicy::Excluded
    );
    assert_eq!(
        f.policy(42, 32, discovery).unwrap(),
        DiscoveryPolicy::Excluded
    );
    assert_eq!(material(f.root.path()), before);
    let db = f.open();
    assert_eq!(
        db.execute(
            "UPDATE employer_exclusion_events SET record='{}' WHERE request=?1",
            [closing.id.0.to_string()]
        )
        .unwrap(),
        1
    );
    drop(db);
    let before = material(f.root.path());
    assert!(f.check(&opening).is_err());
    assert!(f.check(&closing).is_err());
    assert_eq!(
        f.policy(41, 31, discovery).unwrap(),
        DiscoveryPolicy::Excluded
    );
    assert_eq!(material(f.root.path()), before);
}

#[test]
fn unproved_freshness_or_review_does_not_initialize_and_other_connection_is_rejected() {
    let f = Fixture::new();
    let request = f.request(201, f.goal(), Action::Open);
    let original = material(f.root.path());
    let mut writer = f.open();
    let other = f.open();
    let wrong = f.review_guard(&other, &request);
    assert_eq!(
        submit(&mut writer, &wrong, &request, || at(2_000)),
        Err(Unavailable)
    );
    let unreviewed = f.guard(&writer);
    assert_eq!(
        submit(&mut writer, &unreviewed, &request, || at(2_000)),
        Err(Unavailable)
    );
    f.establish();
    let established = f.review_guard(&writer, &request);
    assert_eq!(
        submit(&mut writer, &established, &request, || at(2_000)),
        Err(Unavailable)
    );
    drop(other);
    drop(writer);
    assert_eq!(material(f.root.path()), original);
    assert!(f.check(&request).is_err());
    assert!(f.policy(41, 31, discovery).is_err());
}

#[test]
fn compact_fact_and_receipt_integrity_refuse_valid_looking_substitutions() {
    for (column, replacement) in [
        ("employer", id(32).to_string()),
        ("scope_goal", id(21).to_string()),
        ("request", id(999).to_string()),
    ] {
        let f = Fixture::new();
        let opening = f.request(201, Scope::ApplicantWide, Action::Open);
        f.submit(&opening, 2_000);
        let db = f.open();
        db.execute(
            &format!("UPDATE employer_exclusion_events SET {column}=?1"),
            [replacement],
        )
        .unwrap();
        drop(db);
        let before = material(f.root.path());
        f.reenter(22, 111);
        assert_eq!(f.policy(41, 31, discovery), Err(Unavailable));
        assert_eq!(f.check(&opening), Err(Unavailable));
        let successor = f.request(202, f.goal(), Action::Open);
        let mut writer = f.open();
        let guard = f.review_guard(&writer, &successor);
        assert_eq!(
            submit(&mut writer, &guard, &successor, || at(2_001)),
            Err(Unavailable)
        );
        drop(writer);
        assert_eq!(material(f.root.path()), before);
    }
    for mutate_date in [false, true] {
        let f = Fixture::new();
        let opening = f.request(201, f.goal(), Action::Open);
        let original = f.submit(&opening, 2_000);
        let closing = f.request(202, f.goal(), Action::Close(decision(&original)));
        f.submit(&closing, 2_001);
        let mut changed = original.original;
        if mutate_date {
            changed.committed_at = date(at(2_001)).unwrap();
        } else {
            changed.request.evidence.cue = "Different valid official cue".to_owned();
        }
        let db = f.open();
        db.execute(
            "UPDATE employer_exclusion_events SET record=?1 WHERE request=?2",
            params![encode(&changed).unwrap(), opening.id.0.to_string()],
        )
        .unwrap();
        drop(db);
        let before = material(f.root.path());
        assert_eq!(f.check(&opening), Err(Unavailable));
        assert_eq!(f.check(&closing), Err(Unavailable));
        assert_eq!(f.policy(41, 31, discovery), Ok(DiscoveryPolicy::Clear));
        assert_eq!(material(f.root.path()), before);
    }
}

#[test]
fn temp_trigger_and_utf16_original_are_rejected_before_mutation() {
    let f = Fixture::new();
    let opening = f.request(201, f.goal(), Action::Open);
    f.submit(&opening, 2_000);
    let second = f.request(202, f.goal(), Action::Open);
    let mut writer = f.open();
    writer.execute_batch("CREATE TEMP TRIGGER alter_other AFTER INSERT ON main.employer_exclusion_events BEGIN UPDATE unrelated SET value='unexpected'; END").unwrap();
    assert_eq!(writer.query_row("SELECT count(*) FROM temp.sqlite_schema WHERE name='alter_other' AND type='trigger'", [], |row| row.get::<_, i64>(0)).unwrap(), 1);
    let guard = f.review_guard(&writer, &second);
    let before = material(f.root.path());
    assert_eq!(
        submit(&mut writer, &guard, &second, || at(2_001)),
        Err(Unavailable)
    );
    assert_eq!(
        writer
            .query_row("SELECT value FROM unrelated", [], |row| row
                .get::<_, String>(0))
            .unwrap(),
        "preserve synthetic workspace"
    );
    drop(writer);
    assert_eq!(material(f.root.path()), before);
    assert_eq!(f.check(&second).unwrap(), Check::Unconfirmed);
    let mut reader = f.read();
    reader
        .execute_batch("CREATE TEMP TABLE extra (value INTEGER)")
        .unwrap();
    let guard = f.original_guard(&reader, &opening);
    assert_eq!(
        check_original(&mut reader, &guard, &opening),
        Err(Unavailable)
    );
    drop(reader);
    assert_eq!(material(f.root.path()), before);

    let f = Fixture::new();
    // SQLite sets its page encoding only before the first table is created.
    fs::remove_file(&f.path).unwrap();
    let mut writer = Connection::open(&f.path).unwrap();
    writer.execute_batch("PRAGMA encoding='UTF-16'; CREATE TABLE unrelated (value TEXT NOT NULL); INSERT INTO unrelated VALUES ('preserve synthetic workspace');").unwrap();
    assert_ne!(
        writer
            .query_row("PRAGMA main.encoding", [], |row| row.get::<_, String>(0))
            .unwrap(),
        "UTF-8"
    );
    let request = f.request(201, f.goal(), Action::Open);
    let guard = f.review_guard(&writer, &request);
    let before = material(f.root.path());
    assert_eq!(
        submit(&mut writer, &guard, &request, || at(2_000)),
        Err(Unavailable)
    );
    drop(writer);
    assert_eq!(f.check(&request), Err(Unavailable));
    assert_eq!(material(f.root.path()), before);
}

#[test]
fn passive_reference_is_distinct_from_review_and_unowned_lookup_reveals_no_existence() {
    let f = Fixture::new();
    let opening = f.request(201, f.goal(), Action::Open);
    f.submit(&opening, 2_000);
    f.reenter(22, 122);
    let owned = f.request(202, f.goal(), Action::Open);
    let collision = f.request(201, f.goal(), Action::Open);
    let unknown = f.request(999, f.goal(), Action::Open);
    let before = material(f.root.path());
    let mut reader = f.read();
    let guard = f.original_guard(&reader, &owned);
    assert_eq!(
        check_original(&mut reader, &guard, &collision),
        Err(Unavailable)
    );
    assert_eq!(
        check_original(&mut reader, &guard, &unknown),
        Err(Unavailable)
    );
    assert_eq!(
        check_original(&mut reader, &guard, &owned),
        Ok(Check::Unconfirmed)
    );
    let guard = f.review_guard(&reader, &owned);
    assert_eq!(
        check_original(&mut reader, &guard, &owned),
        Err(Unavailable)
    );
    drop(reader);
    assert_eq!(material(f.root.path()), before);
    f.reenter(21, 123);
    let mut reader = f.read();
    let guard = f.original_guard(&reader, &opening);
    assert!(matches!(
        check_original(&mut reader, &guard, &opening),
        Ok(Check::Recorded(_))
    ));
    for revoke_at in [3, 4] {
        let mut guard = f.original_guard(&reader, &opening);
        guard.reference_revoke_at = Some(revoke_at);
        assert_eq!(
            check_original(&mut reader, &guard, &opening),
            Err(Unavailable)
        );
    }
    drop(reader);
    assert_eq!(material(f.root.path()), before);
}

#[test]
fn custody_must_not_regress_after_admission_or_before_disclosure() {
    for after_commit in [false, true] {
        let f = Fixture::new();
        let opening = f.request(201, f.goal(), Action::Open);
        f.submit(&opening, 2_000);
        let established = f.custody.get();
        let fresh = Custody {
            availability: Availability::Fresh,
            ..established
        };
        let samples = if after_commit {
            vec![fresh, established, established, fresh]
        } else {
            vec![fresh, established, fresh, fresh]
        };
        let second = f.request(202, Scope::ApplicantWide, Action::Open);
        let before = material(f.root.path());
        let mut writer = f.open();
        let mut guard = f.review_guard(&writer, &second);
        guard.samples = samples.clone();
        assert_eq!(
            submit(&mut writer, &guard, &second, || at(2_001)),
            Err(Unavailable)
        );
        drop(writer);
        if after_commit {
            assert!(matches!(f.check(&second), Ok(Check::Recorded(_))));
        } else {
            assert_eq!(f.check(&second).unwrap(), Check::Unconfirmed);
            assert_eq!(material(f.root.path()), before);
        }
        let before = material(f.root.path());
        let mut reader = f.read();
        let mut guard = f.original_guard(&reader, &opening);
        guard.samples = samples;
        assert_eq!(
            check_original(&mut reader, &guard, &opening),
            Err(Unavailable)
        );
        drop(reader);
        assert_eq!(material(f.root.path()), before);
    }
}

#[test]
fn native_bridge_recovers_the_exact_closure_and_remaining_scope_from_a_cold_handle() {
    use super::bridge::*;

    struct AccountHold<'a> {
        fixture: &'a Fixture,
        connection: *mut rusqlite::ffi::sqlite3,
        live: Option<Vec<u8>>,
        retained: Option<Vec<u8>>,
    }
    impl HeldAccount for AccountHold<'_> {
        fn current(&self, connection: &Connection) -> Option<Account> {
            if unsafe { connection.handle() } != self.connection {
                return None;
            }
            let custody = self.fixture.custody.get();
            Some(Account {
                applicant: custody.entry.goal.owner.applicant.0,
                workspace: custody.entry.goal.owner.workspace.0,
                lineage: custody.lineage.0,
                enrollment: custody.entry.enrollment.0,
                selection: custody.entry.selection.0,
                entry: custody.entry.entry.0,
                goal: custody.entry.goal.goal.0,
                availability: if custody.availability == Availability::Fresh {
                    StoreAvailability::Fresh
                } else {
                    StoreAvailability::Established
                },
            })
        }
        fn holds_intent(&self, _: &Connection, intent: Intent, bytes: &[u8]) -> bool {
            (match intent {
                Intent::LiveReview => &self.live,
                Intent::RetainedOriginal => &self.retained,
            })
            .as_deref()
                == Some(bytes)
        }
    }
    struct Supplier {
        foreign: bool,
    }
    impl EmployerEvidence for Supplier {
        fn verified(&self, _: &Connection, account: &Account) -> Option<VerifiedEmployerEvidence> {
            let mut owner = *account;
            if self.foreign {
                owner.applicant = id(400);
            }
            Some(VerifiedEmployerEvidence {
                account: owner,
                company: id(31),
                association: id(41),
                observation: id(141),
                observed_at: at(1_000),
                cue: "Verified synthetic employer".into(),
            })
        }
    }

    for closing in [DecisionScopeChoice::ThisGoal, DecisionScopeChoice::AllGoals] {
        let fixture = Fixture::new();
        let mut writer = fixture.open();
        let mut owner = AccountHold {
            fixture: &fixture,
            connection: unsafe { writer.handle() },
            live: None,
            retained: None,
        };
        assert!(
            freeze_exclusion(
                &writer,
                &owner,
                &Supplier { foreign: true },
                DecisionScopeChoice::ThisGoal
            )
            .is_err()
        );
        let local = freeze_exclusion(
            &writer,
            &owner,
            &Supplier { foreign: false },
            DecisionScopeChoice::ThisGoal,
        )
        .unwrap();
        owner.live = Some(local.as_bytes().to_vec());
        let first = fixture.custody.get();
        let mut changed = first;
        changed.entry.selection = SelectionGeneration(id(500));
        fixture.custody.set(changed);
        assert!(bridge::submit(&mut writer, &owner, &local, || at(2_000)).is_err());
        fixture.custody.set(first);
        assert!(bridge::submit(&mut writer, &owner, &local, || at(2_000)).is_err());
        let local = freeze_exclusion(
            &writer,
            &owner,
            &Supplier { foreign: false },
            DecisionScopeChoice::ThisGoal,
        )
        .unwrap();
        owner.live = Some(local.as_bytes().to_vec());
        assert!(
            bridge::submit(&mut writer, &owner, &local, || at(2_000))
                .unwrap()
                .is_some()
        );
        fixture.custody.set(Custody {
            availability: Availability::Established,
            ..first
        });
        assert!(
            bridge::submit(&mut writer, &owner, &local, || panic!(
                "a review is consumed once"
            ))
            .is_err()
        );
        let wide = freeze_exclusion(
            &writer,
            &owner,
            &Supplier { foreign: false },
            DecisionScopeChoice::AllGoals,
        )
        .unwrap();
        owner.live = Some(wide.as_bytes().to_vec());
        assert!(
            bridge::submit(&mut writer, &owner, &wide, || at(2_001))
                .unwrap()
                .is_some()
        );
        let mut reader = fixture.read();
        let mut reader_owner = AccountHold {
            fixture: &fixture,
            connection: unsafe { reader.handle() },
            live: None,
            retained: None,
        };
        let rows = shelf(&mut reader, &reader_owner, None).unwrap().rows;
        assert_eq!(rows.len(), 2);
        let local_row = rows.iter().find(|row| row.scope == closing).unwrap();
        let closure = freeze_reinstatement(&writer, &owner, local_row).unwrap();
        owner.live = Some(closure.as_bytes().to_vec());
        drop(bridge::submit(&mut writer, &owner, &closure, || at(2_002)).unwrap());
        drop(writer);
        drop(reader);
        fixture.custody.set(Custody {
            entry: entry(1, 21, 200),
            availability: Availability::Established,
            ..first
        });
        reader = fixture.read();
        reader_owner.connection = unsafe { reader.handle() };
        reader_owner.retained = Some(closure.as_bytes().to_vec());
        let baseline = material(fixture.root.path());
        let recovered = bridge::check_original(&mut reader, &reader_owner, closure.as_bytes())
            .unwrap()
            .unwrap();
        assert_eq!(recovered.outcome, ReceiptOutcome::Reinstated);
        assert!(!recovered.decision.active);
        assert_eq!(
            recovered.decision.coverage.all_goals,
            closing == DecisionScopeChoice::ThisGoal
        );
        assert_eq!(
            recovered.decision.coverage.this_goal,
            closing == DecisionScopeChoice::AllGoals
        );
        assert!(bridge::check_original(&mut reader, &reader_owner, local.as_bytes()).is_err());
        assert_eq!(material(fixture.root.path()), baseline);
        if closing == DecisionScopeChoice::ThisGoal {
            for offset in 0..31 {
                fixture.submit(
                    &fixture.request_for(
                        800 + offset,
                        Scope::ApplicantWide,
                        Action::Open,
                        900 + offset,
                        1_000 + offset,
                    ),
                    3_000,
                );
            }
            fixture.reenter(22, 300);
            fixture.submit(
                &fixture.request(999, Scope::Goal(GoalId(id(22))), Action::Open),
                3_001,
            );
            fixture.reenter(21, 200);
            let first = shelf(&mut reader, &reader_owner, None).unwrap();
            assert_eq!(first.rows.len(), 32);
            let cursor = first.next.unwrap();
            let second = shelf(&mut reader, &reader_owner, Some(&cursor)).unwrap();
            assert_eq!(second.rows.len(), 1);
            assert_eq!(second.rows[0].scope, DecisionScopeChoice::ThisGoal);
            assert!(second.next.is_none());
            let no_effect = fixture.submit(
                &fixture.request(1_100, Scope::ApplicantWide, Action::Open),
                3_002,
            );
            assert!(matches!(
                no_effect.original.outcome,
                Outcome::AlreadyExcluded(_)
            ));
            assert!(shelf(&mut reader, &reader_owner, Some(&cursor)).is_err());
        }
    }
}
