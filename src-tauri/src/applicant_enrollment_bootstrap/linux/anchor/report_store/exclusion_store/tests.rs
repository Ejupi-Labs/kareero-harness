use super::{requests::Recovery, *};
use crate::{
    applicant_enrollment_review::local_letter_test_owner,
    employer_exclusion::native_decisions::{
        Account, DecisionScopeChoice, FrozenRequest, Intent, StoreAvailability,
        VerifiedEmployerEvidence, prepared,
    },
};
use private_sqlite::{PreparedPairResult, read_prepared_pair, write_prepared_pair};
use time::OffsetDateTime;

struct Authority<'a> {
    account: Account,
    review: Option<&'a [u8]>,
    original: Option<&'a [u8]>,
}

impl prepared::HeldAccount for Authority<'_> {
    fn current(&self) -> Option<Account> {
        Some(self.account)
    }

    fn holds_intent(&self, intent: Intent, bytes: &[u8]) -> bool {
        match intent {
            Intent::LiveReview => self.review == Some(bytes),
            Intent::RetainedOriginal => self.original == Some(bytes),
        }
    }
}

fn account(
    owner: &HeldWritingOwner<'_>,
    custody: &Custody<'_>,
    goal: Uuid,
    availability: StoreAvailability,
) -> Account {
    let identity = custody.identity();
    Account {
        applicant: owner.receipt.applicant_id,
        workspace: identity.workspace,
        lineage: identity.lineage,
        enrollment: owner.receipt.enrollment_generation,
        selection: owner.receipt.selection_generation,
        entry: Uuid::new_v4(),
        goal,
        availability,
    }
}

fn frozen(account: Account) -> FrozenRequest {
    let authority = Authority {
        account,
        review: None,
        original: None,
    };
    prepared::freeze_exclusion(
        &authority,
        |account| {
            Some(VerifiedEmployerEvidence {
                account: *account,
                company: Uuid::new_v4(),
                association: Uuid::new_v4(),
                observation: Uuid::new_v4(),
                observed_at: OffsetDateTime::UNIX_EPOCH,
                cue: "Synthetic Rail Cooperative, Utrecht".into(),
            })
        },
        DecisionScopeChoice::ThisGoal,
    )
    .unwrap()
}

#[test]
#[ignore = "needs an isolated account"]
fn original_account_reopens_the_pending_request_and_anchors_its_exact_successor() {
    let fixture = local_letter_test_owner::enrolled_for_employer_decisions();
    let goal = Uuid::new_v4();
    let original = with_protected_writing(
        &fixture.config,
        &fixture.root,
        WritingAccess::Write,
        |owner| {
            prepare_first_then(owner, &|| true, |pair, custody| {
                let account = account(owner, custody, goal, StoreAvailability::Fresh);
                let request = frozen(account);
                let mut retained = custody.open_requests()?;
                retained.stage(
                    account,
                    &request,
                    "Synthetic Rail Cooperative",
                    "rail.example",
                )?;
                let saved = retained
                    .find(account, request.as_bytes())?
                    .ok_or(Unconfirmed)?;
                let authority = Authority {
                    account,
                    review: Some(request.as_bytes()),
                    original: Some(saved.bytes()),
                };
                let candidate = write_prepared_pair(pair.write()?, custody, |rows| {
                    prepared::submit(rows, &authority, retained.settled_head(), &request, || {
                        OffsetDateTime::from_unix_timestamp(2_000).unwrap()
                    })
                    .map_err(|_| private_sqlite::PrivateStoreUnavailable)
                });
                assert!(matches!(
                    candidate,
                    PreparedPairResult::CommittedCandidate(_)
                ));
                Ok(request.as_bytes().to_vec())
            })
        },
    )
    .unwrap();

    let path = fixture
        .config
        .join("applicant-enrollment/employer-exclusions.requests");
    let before = std::fs::read(&path).unwrap();
    with_protected_writing(
        &fixture.config,
        &fixture.root,
        WritingAccess::Read,
        |owner| {
            with_existing(owner, &|| true, |pair, custody| {
                let account = account(owner, custody, goal, StoreAvailability::Established);
                let retained = custody.open_requests()?;
                let intent = retained.pending().ok_or(Unconfirmed)?;
                assert_eq!(intent.bytes(), original);
                assert_eq!(intent.company_name, "Synthetic Rail Cooperative");
                assert_eq!(intent.domain, "rail.example");
                let authority = Authority {
                    account,
                    review: None,
                    original: Some(intent.bytes()),
                };
                let pair = pair.ok_or(Unconfirmed)?;
                read_prepared_pair(pair.read(), custody, |rows| {
                    let ledger = prepared::history(rows, &authority)
                        .map_err(|_| private_sqlite::PrivateStoreUnavailable)?;
                    assert_eq!(
                        retained.qualify(&ledger).unwrap(),
                        Recovery::CommittedPending
                    );
                    assert!(
                        prepared::check_original(rows, &authority, &original)
                            .unwrap()
                            .is_some()
                    );
                    Ok(())
                })
                .map_err(|_| Unconfirmed)?;
                let other_goal = Account {
                    goal: Uuid::new_v4(),
                    ..account
                };
                assert!(retained.find(other_goal, &original)?.is_none());
                assert!(retained.applicable(other_goal, None)?.originals.is_empty());
                Ok(())
            })
        },
    )
    .unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), before);

    with_protected_writing(
        &fixture.config,
        &fixture.root,
        WritingAccess::Write,
        |owner| {
            with_existing(owner, &|| true, |pair, custody| {
                let account = account(owner, custody, goal, StoreAvailability::Established);
                let mut retained = custody.open_requests()?;
                let authority = Authority {
                    account,
                    review: None,
                    original: None,
                };
                let pair = pair.ok_or(Unconfirmed)?;
                let history = read_prepared_pair(pair.read(), custody, |rows| {
                    prepared::history(rows, &authority)
                        .map_err(|_| private_sqlite::PrivateStoreUnavailable)
                })
                .map_err(|_| Unconfirmed)?;
                retained.settle(&history)?;
                assert_eq!(retained.qualify(&history)?, Recovery::Settled);
                assert!(retained.pending().is_none());
                assert_eq!(
                    retained.find(account, &original)?.unwrap().bytes(),
                    original
                );

                let rejected = frozen(account);
                retained.stage(
                    account,
                    &rejected,
                    "Synthetic Rail Cooperative",
                    "rail.example",
                )?;
                let disposition = write_prepared_pair(pair.write()?, custody, |_| {
                    Err::<(), _>(private_sqlite::PrivateStoreUnavailable)
                });
                assert_eq!(disposition, PreparedPairResult::RolledBack);
                let unchanged = read_prepared_pair(pair.read(), custody, |rows| {
                    prepared::history(rows, &authority)
                        .map_err(|_| private_sqlite::PrivateStoreUnavailable)
                })
                .map_err(|_| Unconfirmed)?;
                assert_eq!(retained.qualify(&unchanged)?, Recovery::Pending);
                retained.discard_rolled_back(unchanged.head, &disposition)?;
                assert!(retained.pending().is_none());
                assert!(
                    retained
                        .find(account, rejected.as_bytes())?
                        .unwrap()
                        .rolled_back()
                );
                assert_eq!(retained.settled_head(), history.head);
                assert!(
                    retained
                        .stage(
                            account,
                            &rejected,
                            "Synthetic Rail Cooperative",
                            "rail.example"
                        )
                        .is_err()
                );
                let next = frozen(account);
                retained.stage(account, &next, "Synthetic Rail Cooperative", "rail.example")?;
                assert_eq!(retained.pending().unwrap().bytes(), next.as_bytes());
                assert!(retained.find(account, rejected.as_bytes())?.is_none());
                Ok(())
            })
        },
    )
    .unwrap();
    let intact = std::fs::read(&path).unwrap();
    assert!(intact.len() > before.len());

    // The pre-settlement snapshot contains only the header and staged slot.
    // Leave the header, committed history, inode and SQLite pair untouched.
    let header = before.iter().position(|&byte| byte == b'\n').unwrap() + 1 + 16 * 4;
    let zero_slot = vec![0; before.len() - header];
    let writable = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
    std::os::unix::fs::FileExt::write_all_at(&writable, &zero_slot, header as u64).unwrap();
    writable.sync_all().unwrap();
    drop(writable);

    assert!(
        with_protected_writing(
            &fixture.config,
            &fixture.root,
            WritingAccess::Read,
            |owner| {
                with_existing(owner, &|| true, |_, custody| {
                    custody.open_requests().map(|_| ())
                })
            }
        )
        .is_err()
    );
    assert!(
        with_protected_writing(
            &fixture.config,
            &fixture.root,
            WritingAccess::Write,
            |owner| {
                with_existing(owner, &|| true, |_, custody| {
                    let account = account(owner, custody, goal, StoreAvailability::Established);
                    let mut retained = custody.open_requests()?;
                    retained.stage(
                        account,
                        &frozen(account),
                        "Synthetic Rail Cooperative",
                        "rail.example",
                    )
                })
            }
        )
        .is_err()
    );
    let corrupt = std::fs::read(&path).unwrap();
    assert_eq!(&corrupt[..header], &intact[..header]);
    assert_eq!(&corrupt[header..before.len()], &zero_slot);
    assert_eq!(&corrupt[before.len()..], &intact[before.len()..]);
    std::fs::write(&path, intact).unwrap();

    let displaced = path.with_extension("displaced");
    std::fs::rename(&path, &displaced).unwrap();
    std::fs::copy(&displaced, &path).unwrap();
    assert!(
        with_protected_writing(
            &fixture.config,
            &fixture.root,
            WritingAccess::Read,
            |owner| {
                with_existing(owner, &|| true, |_, custody| {
                    custody.open_requests().map(|_| ())
                })
            }
        )
        .is_err()
    );
    println!(
        "KAREERO_EMPLOYER_STORE_CHECK original_account_reopens_the_pending_request_and_anchors_its_exact_successor"
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn an_unsettled_original_stays_checkable_across_a_read_and_blocks_a_second_stage() {
    let fixture = local_letter_test_owner::enrolled_for_employer_decisions();
    let goal = Uuid::new_v4();
    let original = with_protected_writing(
        &fixture.config,
        &fixture.root,
        WritingAccess::Write,
        |owner| {
            prepare_first_then(owner, &|| true, |_, custody| {
                let account = account(owner, custody, goal, StoreAvailability::Fresh);
                let first = frozen(account);
                let mut retained = custody.open_requests()?;
                retained.stage(
                    account,
                    &first,
                    "Synthetic Rail Cooperative",
                    "rail.example",
                )?;
                assert!(
                    retained
                        .discard_rolled_back(
                            prepared::LedgerHead::empty(),
                            &PreparedPairResult::<()>::CheckOriginal,
                        )
                        .is_err()
                );
                assert_eq!(retained.pending().unwrap().bytes(), first.as_bytes());
                let second = frozen(account);
                assert!(
                    retained
                        .stage(
                            account,
                            &second,
                            "Synthetic Rail Cooperative",
                            "rail.example"
                        )
                        .is_err()
                );
                Ok(first.as_bytes().to_vec())
            })
        },
    )
    .unwrap();
    let path = fixture
        .config
        .join("applicant-enrollment/employer-exclusions.requests");
    let before = std::fs::read(&path).unwrap();
    with_protected_writing(
        &fixture.config,
        &fixture.root,
        WritingAccess::Read,
        |owner| {
            with_existing(owner, &|| true, |_, custody| {
                let account = account(owner, custody, goal, StoreAvailability::Fresh);
                let retained = custody.open_requests()?;
                assert_eq!(retained.settled_head(), prepared::LedgerHead::empty());
                assert_eq!(retained.pending().unwrap().bytes(), original);
                assert_eq!(
                    retained.find(account, &original)?.unwrap().bytes(),
                    original
                );
                assert_eq!(retained.applicable(account, None)?.originals.len(), 1);
                Ok(())
            })
        },
    )
    .unwrap();
    // A replacement entry cannot call a settled list empty. It can still
    // recover the applicable original without initializing or writing policy.
    with_protected_writing(
        &fixture.config,
        &fixture.root,
        WritingAccess::Read,
        |owner| {
            let entry = transaction::Entry {
                goal,
                entry: Uuid::new_v4(),
            };
            let live = || true;
            let page =
                transaction::read_page(owner, entry, &live, transaction::ShelfPosition::first())?;
            assert!(page.decisions.is_none());
            assert_eq!(page.originals.originals.len(), 1);
            let pending = &page.originals.originals[0];
            assert!(pending.pending);
            assert_eq!(pending.request, original);
            assert!(matches!(
                transaction::check(owner, entry, &live, &pending.request)?,
                transaction::CheckOutcome::Unconfirmed
            ));
            assert!(transaction::with_account(owner, entry, &live, |_| Ok(())).is_err());
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), before);
    println!(
        "KAREERO_EMPLOYER_STORE_CHECK an_unsettled_original_stays_checkable_across_a_read_and_blocks_a_second_stage"
    );
}
