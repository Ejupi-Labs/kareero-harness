//! Exercise real Campaign settlements against a separately controlled company reader.
use super::{
    Discovery, EmployerDecisions, EmployerMatch, Error, PageOwner, Preview, PublicOpeningPreview,
    Search, SourceHold, employer_settlement_tests::board_job, page_from_snapshot,
    preview_from_snapshot, snapshot_for_search, tests,
};
use crate::campaign::verify::{self, RouteOutcome, RouteRequest};
use std::path::Path;
use uuid::Uuid;

#[cfg(all(target_os = "linux", feature = "protected-employer-discovery"))]
pub(in crate::campaign) use super::employer_settlement_tests::board_mail_job;

#[cfg(all(target_os = "linux", feature = "protected-employer-discovery"))]
pub(in crate::campaign) fn saved_employer_page(
    root: &Path,
    campaign_id: Uuid,
    verification_id: Uuid,
) -> Option<String> {
    let mut db = crate::campaign::open(root, false).unwrap().unwrap();
    let tx = db.transaction().unwrap();
    let groups = super::publication_groups(&tx).unwrap();
    let mut rows = groups
        .values()
        .flat_map(|group| &group.verified)
        .filter(|row| {
            row.current_campaign
                && row.origin.campaign_id == campaign_id
                && row.observation.verification_id == verification_id
        });
    let exact = rows.next()?;
    assert!(rows.next().is_none());
    exact
        .employer_page
        .as_ref()
        .map(|page| page.company_url().to_owned())
}

const NOW: i64 = 20;
const ALDER: Uuid = Uuid::from_u128(1);
const NAMESAKE: Uuid = Uuid::from_u128(2);
const BOARD: &str = "https://boards.greenhouse.io/synthetic/jobs/";

struct Current<'a> {
    revision: &'a str,
    exclude: bool,
}

impl EmployerDecisions for Current<'_> {
    fn binding(&self) -> &str {
        self.revision
    }

    fn resolve(
        &self,
        page: &str,
        board: &str,
        title: &str,
        publisher: &str,
        now: i64,
    ) -> Option<EmployerMatch> {
        assert_eq!(title, "Hardware engineer");
        assert_eq!(publisher, "Alder Works");
        assert_eq!(now, NOW);
        let id = board.strip_prefix(BOARD).unwrap().parse::<u32>().unwrap();
        assert_eq!(
            page,
            format!("https://careers.example.org/jobs/hardware-engineer-{id}")
        );
        (id != 83).then_some(EmployerMatch {
            employer: if id < 62 { ALDER } else { NAMESAKE },
            excluded: self.exclude && id < 62,
        })
    }
}

fn settle(root: &Path, goal: Uuid, posting: u32) {
    let page = format!("https://careers.example.org/jobs/hardware-engineer-{posting}");
    settle_employer_job(
        root,
        goal,
        posting,
        &page,
        "Alder Works",
        "Hardware engineer",
        NOW,
    );
}

pub(crate) fn settle_employer_job(
    root: &Path,
    goal: Uuid,
    posting: u32,
    page: &str,
    publisher: &str,
    title: &str,
    at: i64,
) {
    let selected = tests::unverified_public_attempt(root, goal, "synthetic", posting, at);
    let (receiver, received) = board_job(root, posting, page, publisher, title);
    let reply = tauri::async_runtime::block_on(verify::execute(
        root,
        selected,
        || at,
        |request| async move {
            let RouteRequest::Greenhouse(request) = request else {
                panic!("unexpected adapter")
            };
            let (outcome, page) = receiver.verify_posting_with_page(request).await;
            assert!(page.is_some());
            RouteOutcome::GreenhouseWithPage(outcome, page.map(Box::new))
        },
    ))
    .unwrap();
    received.join().unwrap();
    assert_eq!(reply["status"], "verified");
}

fn owner() -> PageOwner {
    PageOwner {
        child: Uuid::new_v4(),
        parent_generation: Uuid::new_v4(),
        applicant: Uuid::new_v4(),
        enrollment_generation: Uuid::new_v4(),
        selection_generation: Uuid::new_v4(),
    }
}

#[test]
fn remove_a_whole_excluded_page_before_counting_and_retire_old_previews_and_cursors() {
    let root = tempfile::tempdir().unwrap();
    let profile = root.path();
    let goal = tests::goal(profile, "First destination");
    let other = tests::goal(profile, "A later goal");
    for id in 42..=83 {
        settle(profile, goal, id);
    }
    let owner = owner();
    let read = |policy: &Current<'_>, destination| {
        snapshot_for_search(
            profile,
            destination,
            NOW,
            None,
            Some(Discovery { owner, policy }),
        )
        .unwrap()
    };
    let page = |policy: &Current<'_>, cursor| {
        page_from_snapshot(
            read(policy, goal),
            Search {
                terms: String::new(),
                continuation: cursor,
            },
            Some(owner),
        )
    };
    let before = Current {
        revision: "initial",
        exclude: false,
    };
    let blocked = Current {
        revision: "hidden",
        exclude: true,
    };
    let restored = Current {
        revision: "restored",
        exclude: false,
    };
    let original = page(&before, None).unwrap();
    let first = &original.openings[0];
    assert_eq!(first.source_url, format!("{BOARD}42"));
    let preview = || Preview {
        reference: first.reference.clone(),
    };
    assert!(matches!(
        preview_from_snapshot(read(&before, goal), preview()),
        Ok(PublicOpeningPreview::Available { .. })
    ));
    assert!(matches!(
        preview_from_snapshot(read(&before, other), preview()),
        Ok(PublicOpeningPreview::Held { .. })
    ));

    let filtered = page(&blocked, None).unwrap();
    assert_eq!(filtered.openings.len(), 20);
    assert_eq!(filtered.openings[0].source_url, format!("{BOARD}62"));
    assert_eq!(filtered.openings[19].source_url, format!("{BOARD}81"));
    assert_eq!(
        filtered.unavailable_sources,
        [SourceHold::EmployerUnconfirmed].into()
    );
    let last = page(&blocked, Some(filtered.next.unwrap())).unwrap();
    assert_eq!(last.openings.len(), 1);
    assert_eq!(last.openings[0].source_url, format!("{BOARD}82"));
    assert!(last.next.is_none());
    for stale in [&blocked, &restored] {
        assert!(matches!(
            page(stale, Some(original.next.clone().unwrap())),
            Err(Error::StaleRevision)
        ));
        assert!(matches!(
            preview_from_snapshot(read(stale, goal), preview()),
            Ok(PublicOpeningPreview::Held { .. })
        ));
    }
    let again = page(&restored, None).unwrap();
    assert_eq!(again.openings[0].source_url, first.source_url);
    assert_ne!(again.openings[0].reference, first.reference);
    let ordinary = super::search(
        profile,
        goal,
        Search {
            terms: String::new(),
            continuation: None,
        },
        NOW,
        None,
        None,
    )
    .unwrap();
    assert_eq!(ordinary.openings.len(), 20);
    assert!(ordinary.unavailable_sources.is_empty());
    assert_eq!(ordinary.openings[0].source_url, first.source_url);
}
