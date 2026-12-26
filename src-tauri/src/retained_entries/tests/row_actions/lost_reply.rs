use super::*;

#[tokio::test]
async fn losing_the_destination_reply_never_replays_a_row_or_erases_it_on_forget() {
    use RetainedRowStatus::*;
    for agent in [false, true] {
        let f = Fixture::new();
        let caller = &f.caller;
        let page = first_page(&f, agent).await;
        let owner = &page.owner;
        let entry = page.entry;
        let original = released(owner, caller, entry, page.selection);
        let history = caller.profile.join("swiss-listing-access");
        let debit = original_files(&history);
        for row in [&original.saved, &original.pending] {
            let status = owner
                .keep_retained_row_losing_fixture_reply(caller, entry, original.display, row)
                .unwrap();
            assert_eq!(status, Uncertain);
            let bytes = original_files(&caller.profile);
            assert!(
                owner
                    .keep_retained_row(caller, entry, original.display, row)
                    .is_err()
            );
            assert_eq!(original_files(&caller.profile), bytes);
        }
        let next = released(owner, caller, entry, page.selection);
        assert_eq!(
            owner
                .keep_retained_row_losing_fixture_reply(caller, entry, next.display, &next.pending)
                .unwrap(),
            Uncertain
        );
        assert_eq!(original_files(&history), debit);
        let review = owner
            .review_retained_forget(caller, entry, next.display)
            .unwrap();
        assert_eq!(
            owner
                .confirm_retained_forget(caller, entry, next.display, review.reference)
                .unwrap(),
            RetainedForgetStatus::Confirmed
        );
        owner.teardown("main");
        let reopened = Entries::default();
        let current = open_first_search(&f, &reopened, !agent);
        assert!(
            reopened
                .list(caller, current, || ())
                .unwrap()
                .rows
                .is_empty()
        );
        let after = original_files(&caller.profile);
        for (row, wanted) in [
            (&original.saved, Saved),
            (&original.pending, SourceKept),
            (&next.pending, SourceAlreadyKept),
        ] {
            for _ in 0..2 {
                assert_eq!(
                    reopened.check_retained_row(caller, current, row).unwrap(),
                    wanted
                );
            }
            assert!(
                reopened
                    .keep_retained_row(caller, current, original.display, row)
                    .is_err()
            );
        }
        assert_eq!(original_files(&caller.profile), after);
        no_more_reads(&page).await;
    }
}
