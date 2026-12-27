use super::super::{
    schema::{self, StoreVersion},
    test_pair::Pair,
};
use super::*;
use private_sqlite::{PreparedPairResult, read_prepared_pair, write_prepared_pair};

fn intent(goal: Uuid) -> Record {
    Record {
        request: Uuid::new_v4(),
        goal,
        payload: br#"{"fixture":true}"#.to_vec(),
    }
}

fn commit(pair: &Pair, run: impl FnOnce(&PreparedRows<'_>) -> Result<()>) {
    assert!(matches!(
        write_prepared_pair(pair.prepared(), pair, run),
        PreparedPairResult::CommittedCandidate(())
    ));
}

fn load(pair: &Pair) -> History {
    read_prepared_pair(pair.passive(), pair, |rows| {
        schema::require(rows)?;
        History::read(rows)
    })
    .unwrap()
}

#[test]
fn first_explicit_change_commits_the_extension_and_original_head_together() -> Result<()> {
    for version in [StoreVersion::Original, StoreVersion::Openings] {
        let pair = Pair::new();
        commit(&pair, |rows| schema::test_layout(rows, version));
        if version == StoreVersion::Openings && !cfg!(feature = "verified-employer-openings") {
            assert!(read_prepared_pair(pair.passive(), &pair, schema::require).is_err());
            continue;
        }
        let empty = load(&pair);
        assert!(empty.records.is_empty());
        read_prepared_pair(pair.passive(), &pair, |rows| {
            assert!(!installed(rows)?);
            assert!(History::read(rows)? == empty);
            Ok(())
        })
        .unwrap();
        let event = intent(Uuid::new_v4());
        // Lose the first transaction after preparing both components.
        let interrupted = write_prepared_pair(pair.prepared(), &pair, |rows| -> Result<()> {
            append(rows, empty.head, &event)?;
            Err(PrivateStoreUnavailable)
        });
        assert!(!matches!(
            interrupted,
            PreparedPairResult::CommittedCandidate(_)
        ));
        assert!(load(&pair) == empty);
        assert!(empty.check(empty.head, &event)? == Receipt::Absent);
        commit(&pair, |rows| append(rows, empty.head, &event).map(|_| ()));
        let one = load(&pair);
        assert!(one.head.position == 1 && one.records.as_slice() == std::slice::from_ref(&event));
        assert!(one.check(empty.head, &event)? == Receipt::Saved);
        assert!(one.check(one.head, &event).is_err());
        let next = intent(event.goal);
        let other = intent(Uuid::new_v4());
        commit(&pair, |rows| {
            assert!(append(rows, empty.head, &next).is_err());
            assert!(append(rows, one.head, &event).is_err());
            let two = append(rows, one.head, &next)?;
            append(rows, two, &other)?;
            Ok(())
        });
        let saved = load(&pair);
        assert!(saved.records.len() == 3 && saved.check(empty.head, &event)? == Receipt::Saved);
        assert!(saved.check(one.head, &next)? == Receipt::Saved);
        assert!(saved.check(one.head, &intent(event.goal))? == Receipt::Absent);
        let mut changed = event.clone();
        changed.payload.push(b' ');
        assert!(saved.check(empty.head, &changed).is_err());
        changed = event;
        changed.goal = other.goal;
        assert!(saved.check(empty.head, &changed).is_err());
        assert!(load(&pair) == saved);
    }
    Ok(())
}

#[test]
fn a_changed_chain_tail_or_owner_cannot_be_a_new_shelf_or_an_absent_receipt() {
    for statement in [
        "DELETE FROM followed_company_priority_events WHERE position=2",
        "DELETE FROM followed_company_priority_events WHERE position=1",
        "UPDATE followed_company_priority_events SET payload=x'4142' WHERE position=1",
        "DELETE FROM followed_company_priority_head",
        "UPDATE followed_company_priority_head SET position=1",
        "UPDATE followed_company_store SET scope=?1",
    ] {
        let pair = Pair::new();
        commit(&pair, |rows| {
            schema::test_layout(rows, StoreVersion::Original)?;
            let empty = History::read(rows)?;
            let goal = Uuid::new_v4();
            let head = append(rows, empty.head, &intent(goal))?;
            append(rows, head, &intent(goal))?;
            if statement.contains("?1") {
                rows.execute(statement, [&[8u8; 32]])?;
            } else {
                rows.execute(statement, [])?;
            }
            Ok(())
        });
        read_prepared_pair(pair.passive(), &pair, |rows| {
            assert!(History::read(rows).is_err());
            assert!(schema::require(rows).is_err());
            Ok(())
        })
        .unwrap();
    }
}

#[test]
fn a_single_surviving_component_and_similar_tables_are_unreadable() {
    for statement in [
        EVENTS_SQL,
        HEAD_SQL,
        "CREATE TABLE followed_company_priority_head (position INTEGER) STRICT",
    ] {
        let pair = Pair::new();
        commit(&pair, |rows| {
            schema::test_layout(rows, StoreVersion::Original)?;
            rows.execute(statement, [])?;
            Ok(())
        });
        read_prepared_pair(pair.passive(), &pair, |rows| {
            assert!(schema::require(rows).is_err());
            assert!(History::read(rows).is_err());
            Ok(())
        })
        .unwrap();
    }
}

#[test]
fn quotas_apply_before_mutating_the_first_shelf_or_advancing_a_head() {
    let pair = Pair::new();
    commit(&pair, |rows| {
        schema::test_layout(rows, StoreVersion::Original)?;
        let head = History::read(rows)?.head;
        for payload in [vec![], vec![b'a'; MAX_RECORD_BYTES + 1]] {
            let item = Record {
                payload,
                ..intent(Uuid::new_v4())
            };
            assert!(append(rows, head, &item).is_err());
            assert!(!installed(rows)?);
        }
        Ok(())
    });
    let goal = Uuid::new_v4();
    let mut budget = Budget::default();
    for _ in 0..512 {
        budget.include(goal, 1).unwrap();
    }
    assert!(budget.include(goal, 1).is_err());
    let mut budget = Budget::default();
    for _ in 0..8 {
        let other = Uuid::new_v4();
        for _ in 0..32 {
            budget.include(other, 65536).unwrap();
        }
        assert!(budget.include(other, 1).is_err());
    }
    assert!(budget.include(Uuid::new_v4(), 1).is_err());
    let mut budget = Budget::default();
    for _ in 0..4096 {
        budget.include(Uuid::new_v4(), 1).unwrap();
    }
    assert!(budget.include(Uuid::new_v4(), 1).is_err());
}
