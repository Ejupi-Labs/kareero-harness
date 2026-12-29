//! An independent read of the two deliberately saved comparison events.
use super::*;
use crate::{
    applicant_enrollment_bootstrap::linux::company_shelf::{
        CompanyAnswer, CompanyRead, priorities::Snapshot,
    },
    company_priorities::Event,
    saved_goal_entries::{ApplicantAuthority, ApplicantPurpose, Unavailable},
};

type Commit = (Uuid, i64);

fn commits(path: &Path, evidence: &Evidence, last_draft: i64) -> [Commit; 2] {
    let db = immutable(path);
    let exact: bool = db
        .query_row(
            "SELECT (SELECT count(*) FROM followed_company_priority_events)=2
            AND (SELECT count(*) FROM followed_company_priority_head)=1
            AND EXISTS(SELECT 1 FROM followed_company_priority_head
                       WHERE slot=1 AND position=2 AND length(digest)=32)",
            [],
            |row| row.get(0),
        )
        .expect("read the independent priority head");
    assert!(
        exact,
        "exactly two priority events and their independent head"
    );

    let mut statement = db.prepare(
        "SELECT request,goal,payload FROM followed_company_priority_events
         WHERE position=?1 AND length(request)=16 AND length(goal)=16 AND length(payload) BETWEEN 1 AND 65536",
    ).expect("read bounded original priority events");
    let [first, second] = [1, 2].map(|position| {
        let (request, goal, payload): (Vec<u8>, Vec<u8>, Vec<u8>) = statement
            .query_row([position], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })
            .expect("the exact original event position");
        let event = Event::decode(&payload)
            .unwrap_or_else(|_| panic!("qualify the canonical priority event"));
        assert!(
            event.goal() == evidence.goal
                && event.owner_association() == evidence.companies[0].association
                && event.request().as_bytes().as_slice() == request.as_slice()
                && event.goal().as_bytes().as_slice() == goal.as_slice()
                && event.request().get_version_num() == 4
                && event.request().get_variant() == uuid::Variant::RFC4122,
            "bind each priority event to the original company and goal"
        );
        event
    });
    assert!(
        first.association().is_none()
            && second.association() == Some(evidence.companies[0].association)
            && first.expected_heads() == (0, 0)
            && second.expected_heads() == (1, 0)
            && first.request() != second.request()
            && first.at() >= last_draft
            && second.at() >= first.at(),
        "only the two reviewed changes in order after the original drafts"
    );
    [
        (first.request(), first.at()),
        (second.request(), second.at()),
    ]
}

fn passage(url: &str) -> Value {
    json!({"description":"Alder Works","sourceType":"Official company evidence",
        "url":url,"quote":EXCERPT,"accessed":"2023-11-14","published":null,"team":null})
}

fn components(favorable: u16, unknown: u16) -> Value {
    json!({"favorable":favorable,"contrary":0,"conflicting":0,"unknown":unknown})
}

pub(super) fn priority_visits_match(
    [original, peer]: &[Value; 2],
    history: &[Value; 2],
    [first, second]: [Commit; 2],
) -> bool {
    let get_id = |index| {
        original["assessment"]["criteria"]
            .get(index)
            .and_then(|row| row["criterion"]["id"].as_str())
            .and_then(|id| Uuid::parse_str(id).ok())
            .filter(|id| !id.is_nil())
    };
    let (Some(general), Some(platform)) = (get_id(0_usize), get_id(1_usize)) else {
        return false;
    };
    if general == platform || first.0 == second.0 || first.1 > second.1 {
        return false;
    }
    let general =
        json!({"id":general,"text":"Publishes company information","team":null,"importance":3});
    let platform =
        json!({"id":platform,"text":"Predictable shifts","team":"Platform","importance":2});
    let judgment = json!({"id":second.0,"criterion":general["id"],"direction":"supports","passage":passage(URL),
        "official":true,"at":second.1,"status":"active","statusAt":null});
    let unanswered_platform = json!({"criterion":platform,"outcome":"unknown","judgments":[]});
    let base = json!({"criteriaRevision":1,"criteriaEffectiveAt":first.1,"evidenceRevision":0,
    "components":components(0,5),"attention":null,"criteria":[
        {"criterion":general,"outcome":"unknown","judgments":[]}, unanswered_platform
    ]});
    let scored = json!({"criteriaRevision":1,"criteriaEffectiveAt":first.1,"evidenceRevision":1,
    "components":components(3,2),"attention":3,"criteria":[
        {"criterion":general,"outcome":"favorable","judgments":[judgment]}, unanswered_platform
    ]});
    let comparison = json!([
        {"label":"Alder Works · /works","authorityUrl":URL,"attention":3,"components":components(3,2)},
        {"label":"Alder Works · /works","authorityUrl":PEER_PAGE,"attention":null,"components":components(0,5)}
    ]);
    let first =
        json!({"position":1,"at":first.1,"kind":"criteria","assessment":base,"evidence":[]});
    let second =
        json!({"position":2,"at":second.1,"kind":"add","assessment":scored,"evidence":[judgment]});
    let official = |url| json!({"passage":passage(url),"outcome":"confirmed","observedAt":DATE});
    *original == json!({"assessment":scored,"comparison":comparison,"official":official(URL)})
        && *peer
            == json!({"assessment":base,"comparison":comparison,"official":official(PEER_PAGE)})
        && history[0] == json!({"entries":[first,second],"after":null})
        && history[1] == json!({"entries":[first],"after":null})
}

pub(super) fn verify(
    account: &Account,
    issuer: &FirstApplicantAuthority,
    evidence: &Evidence,
    database: &Path,
    last_draft: i64,
) {
    let committed = commits(database, evidence, last_draft);
    let goal = evidence.goal;
    issuer
        .with_purpose_hold(
            ApplicantPurpose::CompanyShelf,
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
                let project = |subject: Company| -> Result<(Value, Value), Unavailable> {
                    let read = |action: CompanyRead<'_>| {
                        let pending = action.read(root, goal, &current)?;
                        action.release(pending, root, goal, &current)?.finish()
                    };
                    let (CompanyAnswer::Original(saved), original) =
                        read(CompanyRead::Result(&subject.receipt(goal)))?
                    else {
                        return Err(Unavailable);
                    };
                    let (CompanyAnswer::Detail(detail), source) =
                        read(CompanyRead::Detail(&saved))?
                    else {
                        return Err(Unavailable);
                    };
                    let current = || {
                        current()?;
                        (original.current() && source.current())
                            .then_some(())
                            .ok_or(Unavailable)
                    };
                    let snapshot = Snapshot::read(root, goal, &detail.expected, None, &current)?;
                    let now = time::OffsetDateTime::now_utc().unix_timestamp();
                    let view = snapshot.current(now, None).map_err(|_| Unavailable)?;
                    let history = snapshot.history(None).map_err(|_| Unavailable)?;
                    current()?;
                    Ok((
                        serde_json::to_value(view).map_err(|_| Unavailable)?,
                        serde_json::to_value(history).map_err(|_| Unavailable)?,
                    ))
                };
                let (original, history) = project(evidence.companies[0])?;
                let (namesake, namesake_history) = project(evidence.companies[1])?;
                assert!(
                    priority_visits_match(
                        &[original, namesake],
                        &[history, namesake_history],
                        committed
                    ),
                    "verify both exact installed priority projections and histories"
                );
                current()
            },
        )
        .expect("read both priorities under the independently held original account");
}
