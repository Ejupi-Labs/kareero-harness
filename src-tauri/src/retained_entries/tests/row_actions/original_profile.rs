use super::*;

fn install_independent_copy(from: &Path, to: &Path) {
    fs::DirBuilder::new().mode(0o700).create(to).unwrap();
    for file in [
        "goals.sqlite3",
        "goal-vacancies.sqlite3",
        "pending-panta-sources-v2.sqlite3",
    ] {
        fs::copy(from.join(file), to.join(file)).unwrap();
    }
}

fn reject_copy(profile: &Path, goal: Uuid, original: &Shown) {
    let owner = Entries::default();
    let caller = Caller {
        window: "main".into(),
        profile: profile.to_owned(),
    };
    let entry = owner.begin_open().unwrap();
    let resolved = owner.accept_goal(&caller, entry, goal).unwrap();
    assert_eq!(resolved.goal.id, goal.to_string());
    let saved = VacancyStore::new(profile);
    let id = goal.to_string();
    assert!(
        saved
            .get(&id, &VacancyStore::id(&id, &original.saved.listing))
            .unwrap()
            .is_some()
    );
    let source = pending_source_store::list(profile, &id).unwrap();
    assert_eq!(
        source[0].operation_id,
        original.pending.operation.to_string()
    );
    let before = original_files(profile);
    for row in [&original.saved, &original.pending] {
        assert!(owner.check_retained_row(&caller, entry, row).is_err());
    }
    assert_eq!(original_files(profile), before);
}

#[tokio::test]
async fn identical_destination_rows_in_a_different_profile_cannot_answer_a_cold_check() {
    let f = Fixture::new();
    let page = first_page(&f, true).await;
    let original = &f.caller.profile;
    let shown = released(&page.owner, &f.caller, page.entry, page.selection);
    for (row, status) in [
        (&shown.saved, RetainedRowStatus::Saved),
        (&shown.pending, RetainedRowStatus::SourceKept),
    ] {
        assert_eq!(
            page.owner
                .keep_retained_row(&f.caller, page.entry, shown.display, row)
                .unwrap(),
            status
        );
    }
    page.owner.teardown("main");
    let other = tempfile::tempdir().unwrap();
    let second = other.path().join("com.ejupilabs.kareero");
    install_independent_copy(original, &second);
    reject_copy(&second, f.first, &shown);

    let held = f._temp.path().join("original-profile");
    fs::rename(original, &held).unwrap();
    install_independent_copy(&held, original);
    reject_copy(original, f.first, &shown);
    fs::rename(original, f._temp.path().join("separate-profile")).unwrap();
    fs::rename(&held, original).unwrap();
    let cold = Entries::default();
    let entry = open_first_search(&f, &cold, false);
    assert_eq!(
        cold.check_retained_row(&f.caller, entry, &shown.saved)
            .unwrap(),
        RetainedRowStatus::Saved
    );
    assert_eq!(
        cold.check_retained_row(&f.caller, entry, &shown.pending)
            .unwrap(),
        RetainedRowStatus::SourceKept
    );
    no_more_reads(&page).await;
}

#[tokio::test]
async fn replacing_the_profile_during_admission_cannot_receive_another_profiles_row() {
    for agent in [false, true] {
        let f = Fixture::new();
        let caller = &f.caller;
        let page = first_page(&f, agent).await;
        let owner = &page.owner;
        let original = &caller.profile;
        let held = f._temp.path().join("held-at-destination");
        for pending in [false, true] {
            let shown = released(owner, caller, page.entry, page.selection);
            let row = if pending {
                &shown.pending
            } else {
                &shown.saved
            };
            let before = original_files(original);
            let result = owner.keep_retained_row_with_fixture_barrier(
                caller,
                page.entry,
                shown.display,
                row,
                || {
                    fs::rename(original, &held).unwrap();
                    fs::DirBuilder::new().mode(0o700).create(original).unwrap();
                },
            );
            assert!(result.is_err() || result.is_ok_and(|s| s == RetainedRowStatus::Uncertain));
            assert_eq!(fs::read_dir(original).unwrap().count(), 0);
            fs::remove_dir(original).unwrap();
            fs::rename(&held, original).unwrap();
            assert_eq!(original_files(original), before);
            assert_eq!(
                owner.check_retained_row(caller, page.entry, row).unwrap(),
                RetainedRowStatus::Missing
            );
            assert!(
                owner
                    .keep_retained_row(caller, page.entry, shown.display, row)
                    .is_err()
            );
        }
        no_more_reads(&page).await;
    }
}
