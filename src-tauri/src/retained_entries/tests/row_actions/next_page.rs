//! The open page, not an earlier display of the same search, owns this local lookup.
use super::*;

fn facts(
    owner: &Entries,
    caller: &Caller,
    handle: Uuid,
    display: Uuid,
) -> Result<(Uuid, u16, String), Unavailable> {
    owner.inspect_displayed_next(caller, handle, display, |next| {
        let next = next.expect("the first page advertised another page");
        (
            next.brief_id(),
            next.offset(),
            next.url().as_str().to_owned(),
        )
    })
}

#[tokio::test]
async fn the_latest_display_can_recover_the_original_next_request_in_either_entry() {
    for agent in [false, true] {
        let f = Fixture::new();
        let caller = &f.caller;
        let page = first_page(&f, agent).await;
        let first = released(&page.owner, caller, page.entry, page.selection);
        let expected = facts(&page.owner, caller, page.entry, first.display).unwrap();
        assert_eq!(expected.1, 18);
        assert_eq!(
            expected.2,
            "https://withpanta.com/api/v1/jobs?q=synthetic+engineer&limit=5&engagement=internship&offset=18"
        );
        page.owner
            .dismiss_retained_display(caller, page.entry, first.display)
            .unwrap();
        assert!(facts(&page.owner, caller, page.entry, first.display).is_err());

        let owner = Entries::default();
        let entry = open_first_search(&f, &owner, !agent);
        let before = original_files(&caller.profile);
        let previous = released(&owner, caller, entry, page.selection);
        let opening = owner
            .compute_first_result(caller, entry, page.selection)
            .unwrap();
        assert!(facts(&owner, caller, entry, previous.display).is_err());
        let (_, display, _) = owner
            .release_first_with_actions(caller, entry, page.selection, opening)
            .unwrap();
        for stale in [first.display, previous.display, Uuid::new_v4()] {
            assert!(facts(&owner, caller, entry, stale).is_err());
        }
        let mut wrong = caller.clone();
        wrong.window = "another".into();
        assert!(facts(&owner, &wrong, entry, display).is_err());
        wrong = caller.clone();
        wrong.profile = f._temp.path().join("unopened");
        assert!(facts(&owner, &wrong, entry, display).is_err());
        assert!(facts(&owner, caller, page.entry, display).is_err());

        let review = owner
            .review_retained_first(caller, entry, first_fields("a different role", true))
            .unwrap()
            .unwrap();
        let removal = owner
            .review_retained_forget(caller, entry, display)
            .unwrap();
        assert_eq!(facts(&owner, caller, entry, display).unwrap(), expected);
        owner
            .cancel_retained_forget(caller, entry, display, removal.reference)
            .unwrap();
        owner
            .dismiss_retained_first(caller, entry, review.consent)
            .unwrap();
        assert_eq!(facts(&owner, caller, entry, display).unwrap(), expected);
        assert_eq!(original_files(&caller.profile), before);
        let other = f.open(&owner, f.other);
        assert!(facts(&owner, caller, entry, display).is_err());
        assert!(facts(&owner, caller, other, display).is_err());
        no_more_reads(&page).await;
    }
}

#[tokio::test]
async fn a_removed_page_in_another_visit_cannot_supply_a_next_request() {
    let f = Fixture::new();
    let caller = &f.caller;
    let page = first_page(&f, false).await;
    let old = released(&page.owner, caller, page.entry, page.selection);
    let owner = Entries::default();
    let entry = open_first_search(&f, &owner, true);
    let current = released(&owner, caller, entry, page.selection);
    let removal = owner
        .review_retained_forget(caller, entry, current.display)
        .unwrap();
    assert_eq!(
        owner
            .confirm_retained_forget(caller, entry, current.display, removal.reference)
            .unwrap(),
        RetainedForgetStatus::Confirmed
    );
    let before = original_files(&caller.profile);
    assert!(
        page.owner
            .inspect_displayed_next(caller, page.entry, old.display, |_| panic!("retired page"))
            .is_err()
    );
    assert_eq!(original_files(&caller.profile), before);
    no_more_reads(&page).await;
}
