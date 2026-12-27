use super::super::{
    open_application::Document,
    schema::{self, StoreVersion},
    test_pair::Pair,
};
use super::*;
use private_sqlite::{PreparedPairResult, read_prepared_pair, write_prepared_pair};

fn event(position: u32, report: u32, kind: EventKind, date: Option<&str>) -> Event {
    Event {
        request: Uuid::new_v4(),
        position,
        report,
        kind,
        date: date.map(str::to_owned),
        recorded_at: 300,
    }
}

#[test]
fn supports_unknown_and_literal_leap_days_without_accepting_invalid_calendar_values() {
    for accepted in ["1900-01-01", "2000-02-29", "2024-02-29", "9999-12-31"] {
        assert!(valid_history_date(accepted));
    }
    for refused in [
        "1899-12-31",
        "1900-02-29",
        "2026-04-31",
        "2024-02-30",
        "2024-2-29",
        "2024-02-29T00:00:00Z",
        "２０２４-02-29",
        "2024-00-30",
        "2024-02-29\n",
    ] {
        assert!(!valid_history_date(refused));
    }
}

#[test]
fn exact_active_report_allows_offer_before_interview_then_keeps_it_after_withdrawal() {
    use EventKind::*;
    let mut stream = Stream::new([1; 32]);
    assert!(stream.accept(&event(1, 1, Offer, None)).is_err());
    stream
        .accept(&event(1, 1, Applied, Some("2026-09-10")))
        .unwrap();
    assert!(stream.accept(&event(2, 1, Applied, None)).is_err());
    assert!(stream.accept(&event(2, 2, Interview, None)).is_err());
    assert!(
        stream
            .accept(&event(2, 1, Offer, Some("2026-09-09")))
            .is_err()
    );
    assert!(stream.accept(&event(3, 1, Offer, None)).is_err());
    stream.accept(&event(2, 1, Offer, None)).unwrap();
    assert!(stream.accept(&event(3, 1, Offer, None)).is_err());
    stream
        .accept(&event(3, 1, Interview, Some("2026-09-10")))
        .unwrap();
    stream.accept(&event(4, 1, Withdrawn, None)).unwrap();
    assert!(stream.accept(&event(5, 1, Interview, None)).is_err());
    stream.accept(&event(5, 5, Applied, None)).unwrap();
    assert!(stream.accept(&event(6, 1, Offer, None)).is_err());
    stream.accept(&event(6, 5, Offer, None)).unwrap();
}

#[test]
fn a_new_application_or_response_reserves_one_place_for_withdrawal() {
    use EventKind::*;
    let mut stream = Stream::new([2; 32]);
    for position in (1..=61).step_by(2) {
        stream
            .accept(&event(position, position, Applied, None))
            .unwrap();
        stream
            .accept(&event(position + 1, position, Withdrawn, None))
            .unwrap();
    }
    stream.accept(&event(63, 63, Applied, None)).unwrap();
    assert!(stream.accept(&event(64, 63, Interview, None)).is_err());
    assert!(stream.accept(&event(64, 63, Offer, None)).is_err());
    stream.accept(&event(64, 63, Withdrawn, None)).unwrap();
    assert!(stream.accept(&event(65, 65, Applied, None)).is_err());
}

fn seed(rows: &PreparedRows<'_>, version: StoreVersion) -> Result<Uuid> {
    schema::test_layout(rows, version)?;
    rows.execute(super::super::open_application::DEFINITION, [])?;
    let (goal, company, association, observation) = (
        Uuid::new_v4(),
        Uuid::new_v4(),
        Uuid::new_v4(),
        Uuid::new_v4(),
    );
    rows.execute("INSERT INTO followed_company_identities VALUES (?1,'Synthetic company','company.invalid',NULL,'fixture')",
        [company.as_bytes()])?;
    rows.execute(
        "INSERT INTO followed_company_follows VALUES (?1,?2,?3,'fixture',?4,?4,'confirmed')",
        rusqlite::params![
            association.as_bytes(),
            goal.as_bytes(),
            company.as_bytes(),
            observation.as_bytes()
        ],
    )?;
    rows.execute("INSERT INTO followed_company_observations VALUES
        (?1,?2,?3,'fixture','fixture','fixture',0,NULL,'fixture',?4,'fixture',NULL,NULL,NULL,NULL,?4)",
        rusqlite::params![observation.as_bytes(), association.as_bytes(), company.as_bytes(), &[1u8; 32]])?;
    let document = Document {
        file_version_id: Uuid::new_v4(),
        filename: "Earlier CV.docx".into(),
        format: "docx".into(),
        content_digest: "a".repeat(64),
    };
    let request = Uuid::new_v4();
    rows.execute("INSERT INTO followed_company_open_applications VALUES(?1,?2,?3,?4,?5,?6,1,123,?7,?8,?9,?10,?11)",
        rusqlite::params![request.as_bytes(), goal.as_bytes(), company.as_bytes(), association.as_bytes(),
            observation.as_bytes(), &[1u8; 32], document.file_version_id.as_bytes(), document.filename,
            document.format, document.content_digest, "Synthetic introduction that must not be copied"])?;
    Ok(request)
}

#[test]
fn prior_layout_is_readable_without_creation_and_the_first_record_survives_a_closed_pair_read() {
    for version in [StoreVersion::Original, StoreVersion::Openings] {
        if version == StoreVersion::Openings && !cfg!(feature = "verified-employer-openings") {
            continue;
        }
        let pair = Pair::new();
        let raw = event(1, 1, EventKind::Applied, None);
        let mut original = None;
        assert!(matches!(
            write_prepared_pair(pair.prepared(), &pair, |rows| {
                let draft = seed(rows, version)?;
                assert!(!log::qualify_extension(rows)?);
                assert!(schema::require(rows).is_ok());
                let prior = log::Ledger::read(rows, draft, [4; 32], Some(raw.request))?;
                assert!(prior.events.is_empty());
                assert!(!log::qualify_extension(rows)?);
                log::append(rows, &prior, &raw)?;
                assert!(schema::require(rows).is_ok());
                original = Some(draft);
                Ok(())
            }),
            PreparedPairResult::CommittedCandidate(())
        ));
        read_prepared_pair(pair.passive(), &pair, |rows| {
            let cold = log::Ledger::read(rows, original.unwrap(), [4; 32], Some(raw.request))?;
            assert!(cold.events == [raw.clone()]);
            assert!(cold.includes(Stream::new([4; 32]).head));
            assert!(log::Ledger::read(rows, original.unwrap(), [5; 32], None).is_err());
            assert!(schema::require(rows).is_ok());
            Ok(())
        })
        .unwrap();
    }
}

#[test]
fn missing_heads_or_entries_and_changed_recording_time_are_refused() {
    for sql in [
        "DELETE FROM followed_company_application_events",
        "DELETE FROM followed_company_application_head",
        "UPDATE followed_company_application_events SET recorded_at=recorded_at+1",
    ] {
        let pair = Pair::new();
        let raw = event(1, 1, EventKind::Applied, None);
        let mut original = None;
        assert!(matches!(
            write_prepared_pair(pair.prepared(), &pair, |rows| {
                let draft = seed(rows, StoreVersion::Original)?;
                let prior = log::Ledger::read(rows, draft, [4; 32], None)?;
                log::append(rows, &prior, &raw)?;
                original = Some(draft);
                Ok(())
            }),
            PreparedPairResult::CommittedCandidate(())
        ));
        assert!(matches!(
            write_prepared_pair(pair.prepared(), &pair, |rows| {
                rows.execute(sql, [])?;
                Ok(())
            }),
            PreparedPairResult::CommittedCandidate(())
        ));
        assert!(
            read_prepared_pair(pair.passive(), &pair, |rows| log::Ledger::read(
                rows,
                original.unwrap(),
                [4; 32],
                None
            ))
            .is_err()
        );
    }
}

#[test]
fn comparing_the_original_attempt_after_a_later_event_preserves_exact_idempotency() {
    let pair = Pair::new();
    let applied = event(1, 1, EventKind::Applied, Some("2026-09-10"));
    let interview = event(2, 1, EventKind::Interview, None);
    let mut revision = None;
    assert!(matches!(
        write_prepared_pair(pair.prepared(), &pair, |rows| {
            let draft = seed(rows, StoreVersion::Original)?;
            let prior = log::Ledger::read(rows, draft, [4; 32], Some(applied.request))?;
            log::append(rows, &prior, &applied)?;
            let current = log::Ledger::read(rows, draft, [4; 32], Some(interview.request))?;
            log::append(rows, &current, &interview)?;
            revision = Some(draft);
            Ok(())
        }),
        PreparedPairResult::CommittedCandidate(())
    ));
    read_prepared_pair(pair.passive(), &pair, |rows| {
        let draft = revision.unwrap();
        let ledger = log::Ledger::read(rows, draft, [4; 32], Some(applied.request))?;
        let original = Stream::new([4; 32]).head;
        assert!(ledger.includes(original) && ledger.head() != original);
        assert!(!ledger.includes(Stream::new([9; 32]).head));
        let frozen = Box::new(Draft {
            request: draft,
            revision: 1,
            saved_at: 123,
            document: Document {
                file_version_id: Uuid::new_v4(),
                filename: "Earlier CV.docx".into(),
                format: "docx".into(),
                content_digest: "a".repeat(64),
            },
            introduction: "An original introduction".into(),
            observation: super::super::super::company_consent::ReviewedObservation {
                source_url: "https://company.invalid".into(),
                final_url: "https://company.invalid".into(),
                publisher: "Company".into(),
                observed_at: 0,
                publisher_date: None,
                excerpt: "Fixture".into(),
                source_body_digest: [4; 32],
                source_proof: "Fixture".into(),
                channel: None,
                opening: None,
            },
        });
        let mut request = Request {
            request: applied.request,
            draft: frozen,
            expected_head: original,
            report: None,
            kind: EventKind::Applied,
            date: applied.date.clone(),
        };
        assert!(matches!(exact_check(&ledger, &request)?, Check::Saved(value) if value == applied));
        request.date = None;
        assert!(exact_check(&ledger, &request).is_err());
        request.date = applied.date.clone();
        request.expected_head = ledger.head();
        assert!(exact_check(&ledger, &request).is_err());
        request.request = Uuid::new_v4();
        assert!(matches!(exact_check(&ledger, &request)?, Check::Absent));
        assert!(log::Ledger::read(rows, Uuid::new_v4(), [7; 32], Some(applied.request)).is_err());
        Ok(())
    })
    .unwrap();
}

#[test]
fn priority_and_application_history_extensions_preserve_each_others_exact_rows_in_both_orders() {
    use super::super::priority_log;
    for priority_first in [true, false] {
        let pair = Pair::new();
        let report = event(1, 1, EventKind::Applied, None);
        let priority = priority_log::Record {
            request: Uuid::new_v4(),
            goal: Uuid::new_v4(),
            payload: b"Original priority log record".to_vec(),
        };
        let mut original = None;
        assert!(matches!(
            write_prepared_pair(pair.prepared(), &pair, |rows| {
                let draft = seed(rows, StoreVersion::Original)?;
                let save_priority = || {
                    let proof = priority_log::History::read(rows)?;
                    priority_log::append(rows, proof.head, &priority)
                };
                if priority_first {
                    save_priority()?;
                }
                let prior = log::Ledger::read(rows, draft, [4; 32], None)?;
                log::append(rows, &prior, &report)?;
                if !priority_first {
                    save_priority()?;
                }
                assert!(schema::require(rows).is_ok());
                original = Some(draft);
                Ok(())
            }),
            PreparedPairResult::CommittedCandidate(())
        ));
        read_prepared_pair(pair.passive(), &pair, |rows| {
            assert!(schema::require(rows).is_ok());
            assert!(priority_log::History::read(rows)?.records == [priority]);
            assert!(
                log::Ledger::read(rows, original.unwrap(), [4; 32], Some(report.request))?.events
                    == [report]
            );
            Ok(())
        })
        .unwrap();
    }
}

#[test]
fn an_optional_table_without_its_independent_companion_is_not_an_old_layout() {
    for orphan in [
        "CREATE TABLE followed_company_application_events (ordinal INTEGER PRIMARY KEY) STRICT",
        "CREATE TABLE followed_company_application_head (slot INTEGER PRIMARY KEY) STRICT",
    ] {
        let pair = Pair::new();
        assert!(matches!(
            write_prepared_pair(pair.prepared(), &pair, |rows| {
                seed(rows, StoreVersion::Original)?;
                rows.execute(orphan, [])?;
                Ok(())
            }),
            PreparedPairResult::CommittedCandidate(())
        ));
        read_prepared_pair(pair.passive(), &pair, |rows| {
            assert!(log::qualify_extension(rows).is_err());
            assert!(schema::require(rows).is_err());
            Ok(())
        })
        .unwrap();
    }
}

fn marker(rows: &PreparedRows<'_>) -> Result<(u32, u32, Vec<u8>)> {
    Ok(rows.query_row(
        "SELECT format, first_ordinal, digest FROM followed_company_application_format WHERE slot=1",
        [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?)
}

#[test]
fn the_first_event_and_presence_witness_commit_together_and_later_events_keep_the_witness() {
    let pair = Pair::new();
    let applied = event(1, 1, EventKind::Applied, None);
    let response = event(2, 1, EventKind::Interview, None);
    let mut revision = None;
    assert!(matches!(
        write_prepared_pair(pair.prepared(), &pair, |rows| {
            let draft = seed(rows, StoreVersion::Original)?;
            let empty = log::Ledger::read(rows, draft, [4; 32], None)?;
            assert!(!log::qualify_extension(rows)? && marker(rows).is_err());
            revision = Some(draft);
            assert!(empty.events.is_empty());
            Ok(())
        }),
        PreparedPairResult::CommittedCandidate(())
    ));
    let draft = revision.unwrap();
    let before = read_prepared_pair(pair.passive(), &pair, |rows| {
        assert!(!log::qualify_extension(rows)?);
        Ok(log::Ledger::read(rows, draft, [4; 32], None)?.head())
    })
    .unwrap();
    let interrupted = write_prepared_pair(pair.prepared(), &pair, |rows| {
        log::append(
            rows,
            &log::Ledger::read(rows, draft, [4; 32], None)?,
            &applied,
        )?;
        assert_eq!(marker(rows)?.0, 1);
        Err::<(), _>(PrivateStoreUnavailable)
    });
    assert!(matches!(interrupted, PreparedPairResult::RolledBack));
    read_prepared_pair(pair.passive(), &pair, |rows| {
        assert!(marker(rows).is_err() && !log::qualify_extension(rows)?);
        assert!(log::Ledger::read(rows, draft, [4; 32], None)?.head() == before);
        Ok(())
    })
    .unwrap();

    let mut witnessed = None;
    assert!(matches!(
        write_prepared_pair(pair.prepared(), &pair, |rows| {
            log::append(
                rows,
                &log::Ledger::read(rows, draft, [4; 32], None)?,
                &applied,
            )?;
            let initial = marker(rows)?;
            assert_eq!((initial.0, initial.1, initial.2.len()), (1, 1, 32));
            assert_ne!(initial.2, [0; 32]);
            log::append(
                rows,
                &log::Ledger::read(rows, draft, [4; 32], None)?,
                &response,
            )?;
            assert_eq!(marker(rows)?, initial);
            witnessed = Some(initial);
            Ok(())
        }),
        PreparedPairResult::CommittedCandidate(())
    ));
    read_prepared_pair(pair.passive(), &pair, |rows| {
        assert_eq!(marker(rows)?, witnessed.unwrap());
        assert!(schema::require(rows).is_ok());
        let cold = log::Ledger::read(rows, draft, [4; 32], Some(applied.request))?;
        assert!(cold.includes(before) && cold.events == [applied, response]);
        Ok(())
    })
    .unwrap();
}

#[test]
fn cold_reader_and_initial_empty_head_check_fail_if_the_witness_outlives_the_pair() {
    for damage in [
        "DROP TABLE followed_company_application_events",
        "DROP TABLE followed_company_application_head",
        "DROP TABLE followed_company_application_events; DROP TABLE followed_company_application_head",
        "DROP TABLE followed_company_application_format",
        "DELETE FROM followed_company_application_format",
        "UPDATE followed_company_application_format SET digest=zeroblob(32)",
    ] {
        let pair = Pair::new();
        let applied = event(1, 1, EventKind::Applied, None);
        let mut original = None;
        assert!(matches!(
            write_prepared_pair(pair.prepared(), &pair, |rows| {
                let draft = seed(rows, StoreVersion::Original)?;
                let initial = log::Ledger::read(rows, draft, [4; 32], None)?;
                original = Some((draft, initial.head()));
                log::append(rows, &initial, &applied)?;
                Ok(())
            }),
            PreparedPairResult::CommittedCandidate(())
        ));
        let (draft, reviewed_empty) = original.unwrap();
        pair.damage_schema(damage);
        read_prepared_pair(pair.passive(), &pair, |rows| {
            if damage.contains("DROP TABLE followed_company_application_events") {
                assert!(marker(rows).is_ok());
            }
            assert!(schema::require(rows).is_err());
            assert!(log::Ledger::read(rows, draft, [4; 32], None).is_err());
            let check = log::Ledger::read(rows, draft, [4; 32], Some(applied.request));
            assert!(!check.is_ok_and(|ledger| ledger.includes(reviewed_empty)));
            Ok(())
        })
        .unwrap();
    }
}

#[test]
fn the_presence_witness_cannot_be_borrowed_from_another_valid_shelf() {
    fn begin(pair: &Pair) -> Vec<u8> {
        let first = event(1, 1, EventKind::Applied, None);
        let mut digest = None;
        assert!(matches!(
            write_prepared_pair(pair.prepared(), pair, |rows| {
                let draft = seed(rows, StoreVersion::Original)?;
                let initial = log::Ledger::read(rows, draft, [4; 32], None)?;
                log::append(rows, &initial, &first)?;
                digest = Some(marker(rows)?.2);
                Ok(())
            }),
            PreparedPairResult::CommittedCandidate(())
        ));
        digest.unwrap()
    }
    let one = Pair::new();
    let two = Pair::new();
    let first = begin(&one);
    let unrelated = begin(&two);
    assert_ne!(first, unrelated);
    assert!(matches!(
        write_prepared_pair(one.prepared(), &one, |rows| {
            assert_eq!(
                rows.execute(
                    "UPDATE followed_company_application_format SET digest=?1 WHERE slot=1",
                    [unrelated.as_slice()],
                )?,
                1
            );
            Ok(())
        }),
        PreparedPairResult::CommittedCandidate(())
    ));
    read_prepared_pair(one.passive(), &one, |rows| {
        assert_eq!(marker(rows)?.2, unrelated);
        assert!(schema::require(rows).is_err());
        Ok(())
    })
    .unwrap();
}
