//! Independent verification of the original closed account's personal records.
use super::*;
use crate::{
    applicant_enrollment_bootstrap::linux::{
        anchor::WritingAccess,
        company_shelf::{
            CompanyAnswer, CompanyRead,
            application_history::{Answer, Event, EventKind, Read},
            open_application::Draft,
        },
    },
    saved_goal_entries::{ApplicantAuthority, ApplicantPurpose, Unavailable},
};

pub(super) fn parse_handoff(raw: &[u8]) -> Option<(&[u8], &str)> {
    let end = raw.len().checked_sub(65)?;
    let (seed, suffix) = raw.split_at(end);
    let marker = std::str::from_utf8(suffix.strip_prefix(b"\n")?).ok()?;
    (!seed.contains(&b'\n') && decode(seed).is_some() && is_digest(marker))
        .then_some((seed, marker))
}

#[derive(Serialize)]
struct DraftRow {
    request: Uuid,
    goal: Uuid,
    company: Uuid,
    association: Uuid,
    observation: Uuid,
    observation_digest: Vec<u8>,
    revision: u32,
    saved_at: i64,
    file: Uuid,
    filename: String,
    format: String,
    digest: String,
    introduction: String,
}

fn uuid(row: &rusqlite::Row<'_>, index: usize) -> rusqlite::Result<Uuid> {
    let bytes = row.get_ref(index)?.as_blob().map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(
            index,
            rusqlite::types::Type::Blob,
            Box::new(error),
        )
    })?;
    Uuid::from_slice(bytes).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(
            index,
            rusqlite::types::Type::Blob,
            Box::new(error),
        )
    })
}

fn valid_uuid(id: Uuid) -> bool {
    id.get_version_num() == 4 && id.get_variant() == uuid::Variant::RFC4122
}

fn draft_rows(db: &rusqlite::Connection, evidence: &Evidence) -> [DraftRow; 2] {
    let mut statement = db.prepare(
        "SELECT request,goal,company,association,observation,observation_digest,revision,saved_at,
                file_version,filename,format,content_digest,introduction
           FROM followed_company_open_applications WHERE revision=?1
            AND length(observation_digest)=32 AND length(CAST(filename AS BLOB)) BETWEEN 1 AND 255
            AND length(CAST(format AS BLOB))=3 AND length(CAST(content_digest AS BLOB))=64
            AND length(CAST(introduction AS BLOB)) BETWEEN 1 AND 4096",
    ).unwrap_or_else(|_| panic!("read the bounded original drafts"));
    let original = evidence.companies[0];
    let drafts = [1_u32, 2].map(|revision| {
        let row = statement
            .query_row([revision], |row| {
                Ok(DraftRow {
                    request: uuid(row, 0)?,
                    goal: uuid(row, 1)?,
                    company: uuid(row, 2)?,
                    association: uuid(row, 3)?,
                    observation: uuid(row, 4)?,
                    observation_digest: row.get(5)?,
                    revision: row.get(6)?,
                    saved_at: row.get(7)?,
                    file: uuid(row, 8)?,
                    filename: row.get(9)?,
                    format: row.get(10)?,
                    digest: row.get(11)?,
                    introduction: row.get(12)?,
                })
            })
            .unwrap_or_else(|_| panic!("read the exact original draft row"));
        let index = (revision - 1) as usize;
        assert!(
            valid_uuid(row.request)
                && row.goal == evidence.goal
                && row.company == original.company
                && row.association == original.association
                && row.observation == original.observation
                && row.revision == revision
                && row.saved_at > 0
                && row.file == evidence.documents[index].file_version_id
                && row.filename == FILENAME
                && row.format == "pdf"
                && row.digest == evidence.documents[index].content_digest
                && row.introduction == INTRODUCTIONS[index],
            "original draft scope and contents"
        );
        row
    });
    assert!(
        drafts[0].request != drafts[1].request && drafts[0].saved_at <= drafts[1].saved_at,
        "distinct ordered original drafts"
    );
    drafts
}

fn binding(seed: &[u8], drafts: &[DraftRow; 2]) -> String {
    let mut hash = Sha256::new();
    hash.update(b"kareero.installed.original-application-drafts.v1\0");
    hash.update((seed.len() as u64).to_be_bytes());
    hash.update(seed);
    hash.update(
        serde_json::to_vec(drafts).unwrap_or_else(|_| panic!("encode the exact draft rows")),
    );
    hex(&hash.finalize())
}

pub(super) fn bind(db: &rusqlite::Connection, evidence: &Evidence, seed: &[u8]) -> String {
    binding(seed, &draft_rows(db, evidence))
}

fn history_rows(db: &rusqlite::Connection, drafts: &[DraftRow; 2]) -> [Event; 2] {
    let exact: bool = db
        .query_row(
            "SELECT (SELECT count(*) FROM followed_company_application_events)=2
          AND (SELECT count(*) FROM followed_company_application_head)=1
          AND EXISTS(SELECT 1 FROM followed_company_application_head
                     WHERE slot=1 AND ordinal=2 AND length(digest)=32)
          AND (SELECT count(*) FROM followed_company_application_format)=1
          AND EXISTS(SELECT 1 FROM followed_company_application_format
                     WHERE slot=1 AND format=1 AND first_ordinal=1 AND length(digest)=32)
          AND NOT EXISTS(SELECT 1 FROM sqlite_schema WHERE name IN
                         ('followed_company_priority_events','followed_company_priority_head'))",
            [],
            |row| row.get(0),
        )
        .unwrap_or_else(|_| panic!("read the exact closed history objects"));
    assert!(exact, "exact history records and no comparison");
    let mut statement = db
        .prepare(
            "SELECT request,draft,position,report,kind,recorded_at
           FROM followed_company_application_events WHERE ordinal=?1 AND event_date IS NULL",
        )
        .unwrap_or_else(|_| panic!("read bounded history rows"));
    let rows = [1_u32, 2].map(|ordinal| {
        let (request, draft, position, report, kind, recorded_at) = statement
            .query_row([ordinal], |row| {
                Ok((
                    uuid(row, 0)?,
                    uuid(row, 1)?,
                    row.get::<_, u32>(2)?,
                    row.get::<_, u32>(3)?,
                    row.get::<_, u32>(4)?,
                    row.get::<_, i64>(5)?,
                ))
            })
            .unwrap_or_else(|_| panic!("read the exact history event"));
        assert!(
            draft == drafts[0].request && kind == ordinal,
            "history belongs to the first original only"
        );
        Event {
            request,
            position,
            report,
            kind: if ordinal == 1 {
                EventKind::Applied
            } else {
                EventKind::Interview
            },
            date: None,
            recorded_at,
        }
    });
    assert!(
        events_match(&rows, drafts),
        "exact ordered reports with unknown dates"
    );
    rows
}

fn events_match(events: &[Event; 2], drafts: &[DraftRow; 2]) -> bool {
    let [first, second] = events;
    [first, second]
        .into_iter()
        .zip([EventKind::Applied, EventKind::Interview])
        .enumerate()
        .all(|(index, (event, kind))| {
            valid_uuid(event.request)
                && event.position == index as u32 + 1
                && event.report == 1
                && event.kind == kind
                && event.date.is_none()
                && event.recorded_at >= drafts[1].saved_at
                && drafts.iter().all(|draft| event.request != draft.request)
        })
        && first.request != second.request
        && first.recorded_at <= second.recorded_at
}

fn draft_matches(row: &DraftRow, draft: &Draft) -> bool {
    row.request == draft.request
        && row.revision == draft.revision
        && row.saved_at == draft.saved_at
        && row.file == draft.document.file_version_id
        && row.filename == draft.document.filename
        && row.format == draft.document.format
        && row.digest == draft.document.content_digest
        && row.introduction == draft.introduction
}

pub(super) fn verify(
    account: &Account,
    issuer: &FirstApplicantAuthority,
    evidence: &Evidence,
    database: &Path,
    seed: &[u8],
    claimed: &str,
) {
    let db = immutable(database);
    let drafts = draft_rows(&db, evidence);
    assert!(
        binding(seed, &drafts) == claimed,
        "the original drafts changed"
    );
    let events = history_rows(&db, &drafts);
    drop(db);
    let goal = evidence.goal;
    issuer
        .with_purpose_hold(
            ApplicantPurpose::OpenApplication,
            &account.profile,
            goal,
            &mut |held| {
                let root = held.company_writing_root().ok_or(Unavailable)?;
                let current = || {
                    let selected = held.selection()?;
                    (root.review_continuity.current()
                        && selected.applicant_id == evidence.applicant.applicant_id
                        && selected.enrollment_generation
                            == evidence.applicant.enrollment_generation
                        && selected.selection_generation == evidence.applicant.selection_generation)
                        .then_some(())
                        .ok_or(Unavailable)
                };
                let read_company = |query: CompanyRead<'_>| {
                    let pending = query.read(root, goal, &current)?;
                    query.release(pending, root, goal, &current)?.finish()
                };
                let (CompanyAnswer::Original(saved), original) =
                    read_company(CompanyRead::Result(&evidence.companies[0].receipt(goal)))?
                else {
                    return Err(Unavailable);
                };
                let (CompanyAnswer::Detail(detail), source) =
                    read_company(CompanyRead::Detail(&saved))?
                else {
                    return Err(Unavailable);
                };
                held.with_open_application_owner(WritingAccess::Read, &mut |owner| {
                    let current = || {
                        current()?;
                        (original.current()
                            && source.current()
                            && owner.current()
                            && owner.original == root.original
                            && owner.receipt.applicant_id == evidence.applicant.applicant_id
                            && owner.receipt.enrollment_generation
                                == evidence.applicant.enrollment_generation
                            && owner.receipt.selection_generation
                                == evidence.applicant.selection_generation)
                            .then_some(())
                            .ok_or(Unavailable)
                    };
                    for (row, expected) in drafts.iter().zip([events.as_slice(), &[]]) {
                        let query = Read::History {
                            expected: &detail.expected,
                            revision: row.revision,
                        };
                        let pending = query.read(root, goal, &current)?;
                        let Answer::History(history) =
                            query.release(pending, root, goal, &current)?.finish()?
                        else {
                            return Err(Unavailable);
                        };
                        if !draft_matches(row, &history.draft)
                            || history.events.as_slice() != expected
                        {
                            return Err(Unavailable);
                        }
                    }
                    current()
                })
            },
        )
        .unwrap_or_else(|_| {
            panic!("read both histories under the independently held original account")
        });
}

#[test]
fn original_binding_covers_each_complete_row_and_seed() {
    let mut drafts = [1, 2].map(|revision| DraftRow {
        request: Uuid::new_v4(),
        goal: Uuid::new_v4(),
        company: Uuid::new_v4(),
        association: Uuid::new_v4(),
        observation: Uuid::new_v4(),
        observation_digest: vec![1; 32],
        revision,
        saved_at: i64::from(revision),
        file: Uuid::new_v4(),
        filename: FILENAME.into(),
        format: "pdf".into(),
        digest: "a".repeat(64),
        introduction: INTRODUCTIONS[(revision - 1) as usize].into(),
    });
    let original = binding(b"seed", &drafts);
    assert_ne!(original, binding(b"different seed", &drafts));
    drafts[1].observation_digest[0] = 2;
    assert_ne!(original, binding(b"seed", &drafts));
    drafts[1].observation_digest[0] = 1;
    drafts.swap(0, 1);
    assert_ne!(original, binding(b"seed", &drafts));
    drafts.swap(0, 1);
    assert_eq!(original, binding(b"seed", &drafts));

    let db = rusqlite::Connection::open_in_memory().unwrap();
    db.execute_batch(
        "CREATE TABLE followed_company_application_events
            (ordinal,request,draft,position,report,kind,event_date,recorded_at);
         CREATE TABLE followed_company_application_head(slot,ordinal,digest);
         CREATE TABLE followed_company_application_format(slot,format,first_ordinal,digest);
         INSERT INTO followed_company_application_head VALUES(1,2,zeroblob(32));
         INSERT INTO followed_company_application_format VALUES(1,1,1,zeroblob(32));",
    )
    .unwrap();
    for position in [1_u32, 2] {
        db.execute(
            "INSERT INTO followed_company_application_events VALUES(?1,?2,?3,?1,1,?1,NULL,?1+2)",
            rusqlite::params![
                position,
                Uuid::new_v4().as_bytes().as_slice(),
                drafts[0].request.as_bytes().as_slice()
            ],
        )
        .unwrap();
    }
    let events = history_rows(&db, &drafts);
    assert!(events_match(&events, &drafts));
    for statement in [
        "UPDATE followed_company_application_events SET event_date='2026-01-02' WHERE ordinal=2",
        "UPDATE followed_company_application_events SET report=2 WHERE ordinal=2",
        "UPDATE followed_company_application_events SET kind=1 WHERE ordinal=2",
        "UPDATE followed_company_application_events SET recorded_at=1 WHERE ordinal=2",
        "UPDATE followed_company_application_events SET draft=zeroblob(16) WHERE ordinal=2",
        "DELETE FROM followed_company_application_format",
        "INSERT INTO followed_company_application_events SELECT 3,request,draft,3,1,3,NULL,recorded_at FROM followed_company_application_events WHERE ordinal=2",
    ] {
        db.execute_batch("SAVEPOINT negative").unwrap();
        db.execute_batch(statement).unwrap();
        assert!(
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| history_rows(&db, &drafts)))
                .is_err()
        );
        db.execute_batch("ROLLBACK TO negative; RELEASE negative")
            .unwrap();
    }
}
