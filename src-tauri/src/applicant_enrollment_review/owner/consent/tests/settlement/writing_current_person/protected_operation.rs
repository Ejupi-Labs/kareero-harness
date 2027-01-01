//! Exercise the real private entry before lending any protected writing data.
//! The existing advisory visit remains an independent eligibility control.
use super::*;
use crate::applicant_enrollment_bootstrap::linux::anchor::WritingAccess;
use crate::applicant_enrollment_review::owner::writing::ProtectedWritingCompletion;
use std::io::ErrorKind;
use std::os::unix::fs::OpenOptionsExt;

#[derive(Clone, Copy)]
enum Access {
    Read,
    Write,
}

/// Bind the fixture observations to the real protected native operation and
/// its separate release. The observations run inside actual writing custody.
struct Candidate<'a> {
    owner: ApplicantSetupReviews,
    config: &'a Path,
    location: &'a Path,
}

impl<'a> Candidate<'a> {
    fn new(config: &'a Path, location: &'a Path) -> Self {
        Self {
            owner: ApplicantSetupReviews::default(),
            config,
            location,
        }
    }

    fn enter(&self) -> WritingVisit {
        self.owner
            .enter_writing_visit(self.owner.writing_document().unwrap())
            .unwrap()
    }

    fn compute(
        &self,
        visit: WritingVisit,
        access: Access,
        mut use_original: impl FnMut() + 'static,
    ) -> ProtectedWritingCompletion<()> {
        let access = match access {
            Access::Read => WritingAccess::Read,
            Access::Write => WritingAccess::Write,
        };
        self.owner
            .use_protected_writing(self.config, self.location, visit, access, |_| {
                use_original();
                Ok(())
            })
    }

    fn release(&self, completion: ProtectedWritingCompletion<()>) -> Eligibility {
        match self
            .owner
            .deliver_protected_writing(self.config, self.location, completion)
        {
            Some(()) => Eligibility::Eligible,
            None => Eligibility::Unavailable,
        }
    }
}

pub(super) fn first_original() -> (PathBuf, PathBuf, EnrollmentReceipt) {
    let (location, config) = fixture();
    let owner = ApplicantSetupReviews::default();
    let (_, proposal) = begin_named_window(&owner, &location, &config);
    let NamedEnrollmentResult::Confirmed {
        receipt,
        restart_verified: true,
        ..
    } = owner.confirm_named(&config, &location, proposal.review_id)
    else {
        panic!("one positively settled original is required for the native case");
    };
    assert_eq!(original_record(&config).0, receipt);
    assert_eq!(original_settlement_counts(&config, &location), [1, 1, 1, 1]);
    eprintln!("PROTECTED_WRITING_FIXTURE_ENTERED");
    (location, config, receipt)
}

/// A separate open description proves actual lock contention. It never
/// unlocks or consumes the native owner's handle.
fn probe(path: &Path, mode: libc::c_int) -> Option<File> {
    let directory = fs::symlink_metadata(path).unwrap().is_dir();
    let flags = libc::O_NOFOLLOW | if directory { libc::O_DIRECTORY } else { 0 };
    let path = if directory {
        path.join(".")
    } else {
        path.to_owned()
    };
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(flags)
        .open(path)
        .unwrap();
    let status = unsafe { libc::flock(file.as_raw_fd(), mode | libc::LOCK_NB) };
    if status == 0 {
        Some(file)
    } else {
        assert_eq!(
            std::io::Error::last_os_error().kind(),
            ErrorKind::WouldBlock
        );
        None
    }
}

fn registry_transaction_released(main: &File) -> bool {
    // SQLite's Unix pager uses the standard lock-byte range beginning at
    // PENDING_BYTE (pending, reserved, and all shared bytes). A Linux OFD
    // conflict query sees even this process's POSIX locks. It acquires no
    // lock, opens no SQLite connection, and never modifies a store.
    let mut lock: libc::flock = unsafe { std::mem::zeroed() };
    lock.l_type = libc::F_WRLCK as _;
    lock.l_whence = libc::SEEK_SET as _;
    lock.l_start = 0x4000_0000;
    lock.l_len = 512;
    assert_eq!(
        unsafe { libc::fcntl(main.as_raw_fd(), libc::F_OFD_GETLK, &mut lock) },
        0
    );
    i32::from(lock.l_type) == libc::F_UNLCK
}

fn calls() -> (Rc<RefCell<usize>>, impl FnMut() + 'static) {
    let count = Rc::new(RefCell::new(0));
    let inside = count.clone();
    (count, move || *inside.borrow_mut() += 1)
}

#[test]
#[ignore = "needs an isolated account"]
fn uncontended_candidate_enters_current_original_and_leaves_every_store_unchanged() {
    let (location, config, _) = first_original();
    let candidate = Candidate::new(&config, &location);
    let token = candidate.enter();
    let before = snapshot(&config, &location);
    let (entered, observe) = calls();
    let done = candidate.compute(token, Access::Read, observe);
    let result = candidate.release(done);
    assert_eq!(snapshot(&config, &location), before);
    assert_eq!((*entered.borrow(), result), (1, Eligibility::Eligible));
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct LockObservation {
    account_exclusive: bool,
    preparation_exclusive: bool,
    registry_transaction_released: bool,
    writing_shared: bool,
    writing_exclusive: bool,
}

fn observed_locks(
    candidate: &Candidate<'_>,
    token: WritingVisit,
    access: Access,
) -> (Eligibility, Vec<LockObservation>) {
    let config = candidate.config.to_owned();
    // Retain this separate read-only file for the entire use. Closing an
    // extra descriptor during the actual registry read could interfere with
    // SQLite's process locks, which the observation must never do.
    let registry = Rc::new(
        fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open(reserved_child(&config, candidate.location).join("applicant-registry.sqlite3"))
            .unwrap(),
    );
    let registry_probe = registry.clone();
    let root = writing_root(&config, candidate.location);
    let records = Rc::new(RefCell::new(Vec::new()));
    let inside = records.clone();
    let done = candidate.compute(token, access, move || {
        let control = config
            .join("applicant-enrollment")
            .join("applicant-preparation.log");
        // Release each successful probe before attempting the next one.
        let account_exclusive = probe(&config, libc::LOCK_EX).is_some();
        let preparation_exclusive = probe(&control, libc::LOCK_EX).is_some();
        let registry_transaction_released = registry_transaction_released(&registry_probe);
        let writing_shared = probe(&root, libc::LOCK_SH).is_some();
        let writing_exclusive = probe(&root, libc::LOCK_EX).is_some();
        inside.borrow_mut().push(LockObservation {
            account_exclusive,
            preparation_exclusive,
            registry_transaction_released,
            writing_shared,
            writing_exclusive,
        });
    });
    let outcome = candidate.release(done);
    drop(registry);
    let observed = records.borrow().clone();
    eprintln!("PROTECTED_WRITING_LOCKS outcome={outcome:?} observed={observed:?}");
    (outcome, observed)
}

#[test]
#[ignore = "needs an isolated account"]
fn protected_read_keeps_account_and_control_after_registry_close_and_shares_only_writing_reads() {
    let (location, config, _) = first_original();
    let candidate = Candidate::new(&config, &location);
    let token = candidate.enter();
    let before = snapshot(&config, &location);
    let (outcome, observed) = observed_locks(&candidate, token, Access::Read);
    assert_eq!(snapshot(&config, &location), before);
    assert_eq!(outcome, Eligibility::Eligible);
    assert_eq!(
        observed,
        [LockObservation {
            account_exclusive: false,
            preparation_exclusive: false,
            registry_transaction_released: true,
            writing_shared: true,
            writing_exclusive: false,
        }],
        "a positive protected read must exclude a writing-directory mutation after the registry closes"
    );
    // No directory or account lock survives the bounded use.
    assert!(probe(&writing_root(&config, &location), libc::LOCK_EX).is_some());
    assert!(probe(&config, libc::LOCK_EX).is_some());
}

#[test]
#[ignore = "needs an isolated account"]
fn protected_mutation_excludes_even_shared_writing_custody_after_registry_close() {
    let (location, config, _) = first_original();
    let candidate = Candidate::new(&config, &location);
    let token = candidate.enter();
    let before = snapshot(&config, &location);
    let (outcome, observed) = observed_locks(&candidate, token, Access::Write);
    assert_eq!(snapshot(&config, &location), before);
    assert_eq!(outcome, Eligibility::Eligible);
    assert_eq!(
        observed,
        [LockObservation {
            account_exclusive: false,
            preparation_exclusive: false,
            registry_transaction_released: true,
            writing_shared: false,
            writing_exclusive: false,
        }],
        "an admitted mutation must hold exclusive custody of the original writing directory"
    );
    assert!(probe(&writing_root(&config, &location), libc::LOCK_EX).is_some());
}

#[test]
#[ignore = "needs an isolated account"]
fn account_writer_winning_before_candidate_use_never_opens_the_settlement() {
    let (location, config, _) = first_original();
    let candidate = Candidate::new(&config, &location);
    let token = candidate.enter();
    let competing = probe(&config, libc::LOCK_EX).expect("independent account owner admitted");
    let before = snapshot(&config, &location);
    let (entered, observe) = calls();
    let outcome = without_opening(&config.join("applicant-enrollment").join(PUBLISHED), || {
        candidate.release(candidate.compute(token, Access::Read, observe))
    });
    assert_eq!((*entered.borrow(), outcome), (0, Eligibility::Unavailable));
    assert_eq!(snapshot(&config, &location), before);
    drop(competing);
    assert!(probe(&config, libc::LOCK_EX).is_some());
}

fn refuse_contended_use(access: Access, competing_lock: libc::c_int) {
    let (location, config, _) = first_original();
    let root = writing_root(&config, &location);
    let competing = probe(&root, competing_lock).expect("independent directory owner admitted");
    let before = snapshot(&config, &location);

    // This existing advisory result may still be positive. Its contract does
    // not admit a source read, commit or access to personal writing contents.
    assert_available(observe_original(&config, &location, || {}));

    let candidate = Candidate::new(&config, &location);
    let token = candidate.enter();
    let (entered, observe) = calls();
    let outcome = candidate.release(candidate.compute(token, access, observe));
    let count = *entered.borrow();
    eprintln!("PROTECTED_WRITING_CONTENDED callback={count} outcome={outcome:?}");
    assert_eq!(snapshot(&config, &location), before);
    drop(competing);
    assert!(probe(&root, libc::LOCK_EX).is_some());
    assert_eq!(
        (count, outcome),
        (0, Eligibility::Unavailable),
        "a conflicting original-directory owner must prevent entry into personal data access"
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn directory_writer_winning_before_protected_read_does_not_change_advisory_eligibility() {
    refuse_contended_use(Access::Read, libc::LOCK_EX);
}

#[test]
#[ignore = "needs an isolated account"]
fn directory_reader_winning_before_protected_mutation_does_not_change_advisory_eligibility() {
    refuse_contended_use(Access::Write, libc::LOCK_SH);
}

pub(super) fn select_original_again(config: &Path, location: &Path, original: &EnrollmentReceipt) {
    use rusqlite::params;
    let registry = reserved_child(config, location);
    let generation = [70u8; 16];
    // Exactly the existing controlled selection protocol: acquire conflicting
    // account custody before the test-only registry transaction, never
    // pretend ordinary applicant selection is available in this milestone.
    with_selection_fixture(config, &registry, |db| {
        db.execute_batch("PRAGMA foreign_keys=ON; BEGIN IMMEDIATE;")
            .unwrap();
        db.execute(
            "INSERT INTO applicant_receipts VALUES (?1,1,'selection','selected',?2,?3,?4,?5,?6)",
            params![
                [71u8; 16],
                [73u8; 16],
                [74u8; 32],
                original.applicant_id.as_bytes().as_slice(),
                original.enrollment_generation.as_bytes().as_slice(),
                generation
            ],
        )
        .unwrap();
        db.execute(
            "UPDATE applicant_selection SET applicant=?1,enrollment=?2,generation=?3 WHERE slot=1",
            params![
                original.applicant_id.as_bytes().as_slice(),
                original.enrollment_generation.as_bytes().as_slice(),
                generation
            ],
        )
        .unwrap();
        db.execute_batch("COMMIT;").unwrap();
    });
}

fn assert_native_selection_changed(
    config: &Path,
    location: &Path,
    original: &EnrollmentReceipt,
    returned_to_original: bool,
) {
    read_returning(config, location, |snapshot| {
        assert_eq!(&snapshot.original, original);
        assert_ne!(snapshot.active, snapshot.original);
        if returned_to_original {
            assert_eq!(snapshot.active.applicant_id, original.applicant_id);
            assert_eq!(
                snapshot.active.enrollment_generation,
                original.enrollment_generation
            );
            assert_eq!(
                snapshot.active.selection_generation,
                Uuid::from_bytes([70u8; 16])
            );
        } else {
            assert_ne!(snapshot.active.applicant_id, original.applicant_id);
        }
    })
    .unwrap();
}

fn refuse_selection_before_use(returned_to_original: bool) {
    let (location, config, original) = first_original();
    let candidate = Candidate::new(&config, &location);
    let token = candidate.enter();
    // An actual conflicting account owner selects a different same-name
    // applicant before the worker gets an opportunity to admit the visit.
    add_distinct_same_name_selection(&config, &location, &original);
    if returned_to_original {
        select_original_again(&config, &location, &original);
    }
    assert_native_selection_changed(&config, &location, &original, returned_to_original);
    assert_held(observe_original(&config, &location, || {}));
    let before = snapshot(&config, &location);
    let (entered, observe) = calls();
    let outcome = candidate.release(candidate.compute(token, Access::Read, observe));
    let count = *entered.borrow();
    eprintln!("PROTECTED_WRITING_SELECTION_BEFORE callback={count} outcome={outcome:?}");
    assert_eq!(snapshot(&config, &location), before);
    assert_eq!(
        (count, outcome),
        (0, Eligibility::Unavailable),
        "a changed active original must prevent entry into protected use, not merely suppress its final display"
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn different_same_name_selection_wins_before_admission() {
    refuse_selection_before_use(false);
}

#[test]
#[ignore = "needs an isolated account"]
fn returning_to_the_same_applicant_with_a_new_generation_wins_before_admission() {
    refuse_selection_before_use(true);
}

fn refuse_selection_before_release(returned_to_original: bool) {
    let (location, config, original) = first_original();
    let candidate = Candidate::new(&config, &location);
    let token = candidate.enter();
    let account = config.clone();
    let protected_owner = Rc::new(RefCell::new(Vec::new()));
    let inside = protected_owner.clone();
    let before_compute = snapshot(&config, &location);
    let completion = candidate.compute(token, Access::Read, move || {
        // A real contender loses while the native account fence is held.
        inside
            .borrow_mut()
            .push(probe(&account, libc::LOCK_EX).is_none());
    });
    assert_eq!(&*protected_owner.borrow(), &[true]);
    assert_available(completion.fixture_outcome());
    assert_eq!(snapshot(&config, &location), before_compute);
    // The bounded worker has closed; the controlled selection transaction
    // can now win while the old reply is outstanding in the same visit.
    assert!(probe(&config, libc::LOCK_EX).is_some());
    add_distinct_same_name_selection(&config, &location, &original);
    if returned_to_original {
        select_original_again(&config, &location, &original);
    }
    assert_native_selection_changed(&config, &location, &original, returned_to_original);
    let before_release = snapshot(&config, &location);
    let outcome = candidate.release(completion);
    eprintln!("PROTECTED_WRITING_SELECTION_BEFORE_RELEASE outcome={outcome:?}");
    assert_eq!(snapshot(&config, &location), before_release);
    assert_eq!(
        outcome,
        Eligibility::Unavailable,
        "an outstanding protected result cannot cross a later active selection, even on the same live pane"
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn different_same_name_selection_after_completed_use_withholds_old_delivery() {
    refuse_selection_before_release(false);
}

#[test]
#[ignore = "needs an isolated account"]
fn original_applicant_with_new_generation_after_completed_use_withholds_old_delivery() {
    refuse_selection_before_release(true);
}

#[test]
#[ignore = "needs an isolated account"]
fn retirement_winning_before_candidate_admission_never_enters_protected_data() {
    let (location, config, _) = first_original();
    let candidate = Candidate::new(&config, &location);
    let token = candidate.enter();
    assert!(candidate.owner.leave_writing_visit(token));
    let before = snapshot(&config, &location);
    let (entered, observe) = calls();
    let closure = candidate.compute(token, Access::Read, observe);
    assert_held(candidate.release(closure));
    assert_eq!(*entered.borrow(), 0);
    assert_eq!(snapshot(&config, &location), before);
}

#[test]
#[ignore = "needs an isolated account"]
fn retirement_during_candidate_use_releases_custody_without_reviving_the_old_visit() {
    let (location, config, _) = first_original();
    let candidate = Candidate::new(&config, &location);
    let token = candidate.enter();
    let owner = candidate.owner.clone();
    let before = snapshot(&config, &location);
    let newer = Rc::new(RefCell::new(None));
    let created = newer.clone();
    let completion = candidate.compute(token, Access::Read, move || {
        assert!(owner.leave_writing_visit(token));
        let next = owner
            .enter_writing_visit(owner.writing_document().unwrap())
            .unwrap();
        assert_ne!(token, next);
        assert!(created.replace(Some(next)).is_none());
    });
    assert_held(candidate.release(completion));
    assert!(probe(&config, libc::LOCK_EX).is_some());
    assert!(probe(&writing_root(&config, &location), libc::LOCK_EX).is_some());
    let next = newer
        .borrow()
        .expect("replacement admitted during original use");
    let (entered, observe) = calls();
    assert_available(candidate.release(candidate.compute(next, Access::Read, observe)));
    assert_eq!(*entered.borrow(), 1);
    assert_eq!(snapshot(&config, &location), before);
}

#[test]
#[ignore = "needs an isolated account"]
fn retirement_after_completed_use_withholds_delivery_and_preserves_a_newer_visit() {
    let (location, config, _) = first_original();
    let candidate = Candidate::new(&config, &location);
    let token = candidate.enter();
    let before = snapshot(&config, &location);
    let (entered, observe) = calls();
    let completion = candidate.compute(token, Access::Read, observe);
    assert_available(completion.fixture_outcome());
    assert_eq!(*entered.borrow(), 1);
    assert!(candidate.owner.leave_writing_visit(token));
    let newer = candidate.enter();
    assert_ne!(token, newer);
    assert_held(candidate.release(completion));
    let (entered, observe) = calls();
    assert_available(candidate.release(candidate.compute(newer, Access::Read, observe)));
    assert_eq!(*entered.borrow(), 1);
    assert_eq!(snapshot(&config, &location), before);
}

#[test]
#[ignore = "needs an isolated account"]
fn page_replacement_refuses_old_queued_and_completed_uses_without_reopening_them() {
    let (location, config, _) = first_original();
    let candidate = Candidate::new(&config, &location);
    let old_document = candidate.owner.writing_document().unwrap();
    let completed = candidate.enter();
    let before = snapshot(&config, &location);
    let (entered, observe) = calls();
    let completion = candidate.compute(completed, Access::Read, observe);
    assert_available(completion.fixture_outcome());
    assert_eq!(*entered.borrow(), 1);
    let queued = candidate.enter();
    candidate.owner.page_replaced();
    assert!(candidate.owner.enter_writing_visit(old_document).is_none());
    let (entered, observe) = calls();
    without_opening(&config.join("applicant-enrollment").join(PUBLISHED), || {
        assert_held(candidate.release(completion));
        assert_held(candidate.release(candidate.compute(queued, Access::Read, observe)));
    });
    assert_eq!(*entered.borrow(), 0);
    let fresh = candidate.enter();
    let (entered, observe) = calls();
    assert_available(candidate.release(candidate.compute(fresh, Access::Read, observe)));
    assert_eq!(*entered.borrow(), 1);
    assert_eq!(snapshot(&config, &location), before);
}
