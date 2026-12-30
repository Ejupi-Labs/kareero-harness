use super::{
    NativeRecords, first_follow_inventory, original_writing_root, second_follow_inventory,
};

const REGISTRY: &str = "profile/applicant-registry-12233445566748899aabbccddeeff001";
const WRITING: &str = "profile/applicant-registry-12233445566748899aabbccddeeff001/applicant-writing-12233445566748899aabbccddeeff002";
const NAMESPACE: &str = "followed-companies-12233445566748899aabbccddeeff003";
const REPORT: &str = "prior-application-reports.sqlite3";
const MAIN: &str = "followed-companies.sqlite3";
const JOURNAL: &str = "followed-companies.sqlite3-journal";

fn inventory() -> NativeRecords {
    let directory = |inode| (7, inode, libc::S_IFDIR | 0o700, String::new());
    let file = |inode| (7, inode, libc::S_IFREG | 0o600, "0".repeat(64));
    NativeRecords::from([
        (REGISTRY.into(), directory(1)),
        (WRITING.into(), directory(2)),
        (format!("{WRITING}/{REPORT}"), file(3)),
        (format!("{WRITING}/{REPORT}-journal"), file(4)),
        ("profile/goal-agent.sqlite3".into(), file(5)),
        (
            "config/applicant-enrollment/prior-application-reports.owner".into(),
            file(6),
        ),
    ])
}

fn followed(before: &NativeRecords, parent: &str) -> NativeRecords {
    let directory = format!("{parent}/{NAMESPACE}");
    let mut after = before.clone();
    after.extend([
        (
            directory.clone(),
            (7, 7, libc::S_IFDIR | 0o700, String::new()),
        ),
        (
            format!("{directory}/{MAIN}"),
            (7, 8, libc::S_IFREG | 0o600, "a".repeat(64)),
        ),
        (
            format!("{directory}/{JOURNAL}"),
            (7, 9, libc::S_IFREG | 0o600, "b".repeat(64)),
        ),
    ]);
    after
}

#[test]
fn the_original_report_pair_identifies_one_enrolled_writing_root() {
    let before = inventory();
    assert_eq!(original_writing_root(&before), Some(WRITING));
    for missing in [WRITING.to_owned(), format!("{WRITING}/{REPORT}-journal")] {
        let mut changed = before.clone();
        changed.remove(&missing);
        assert!(original_writing_root(&changed).is_none());
    }
    let mut crossed = before.clone();
    let report = crossed[&format!("{WRITING}/{REPORT}")].clone();
    crossed.insert(format!("{REGISTRY}/lookalike/{REPORT}"), report);
    assert!(original_writing_root(&crossed).is_none());
}

#[test]
fn follow_can_add_only_the_native_pair_under_the_original_writing_root() {
    let before = inventory();
    let after = followed(&before, WRITING);
    assert!(first_follow_inventory(&before, &after, WRITING));
    assert!(!first_follow_inventory(&before, &before, WRITING));
    assert!(!first_follow_inventory(
        &before,
        &followed(&before, REGISTRY),
        WRITING
    ));
    assert!(!first_follow_inventory(&before, &after, REGISTRY));
    let directory = format!("{WRITING}/{NAMESPACE}");
    let mut existing = before.clone();
    let stray = format!("{WRITING}/followed-companies-12233445566748899aabbccddeeff004");
    existing.insert(stray, (7, 17, libc::S_IFDIR | 0o700, String::new()));
    assert!(!first_follow_inventory(
        &existing,
        &followed(&existing, WRITING),
        WRITING
    ));
    for missing in [
        "profile/goal-agent.sqlite3".to_owned(),
        format!("{directory}/{JOURNAL}"),
    ] {
        let mut changed = after.clone();
        changed.remove(&missing);
        assert!(!first_follow_inventory(&before, &changed, WRITING));
    }
    for extra in [
        format!("{directory}/{MAIN}-wal"),
        "profile/unexpected.sqlite3".into(),
    ] {
        let mut changed = after.clone();
        changed.insert(extra, (7, 19, libc::S_IFREG | 0o600, "f".repeat(64)));
        assert!(!first_follow_inventory(&before, &changed, WRITING));
    }
    let original = "profile/goal-agent.sqlite3";
    let mut replaced = after.clone();
    replaced.get_mut(original).unwrap().1 += 1;
    assert!(!first_follow_inventory(&before, &replaced, WRITING));
    let mut overwritten = after.clone();
    overwritten.get_mut(original).unwrap().3 = "f".repeat(64);
    assert!(!first_follow_inventory(&before, &overwritten, WRITING));
    let mut aliased = after.clone();
    aliased.get_mut(&format!("{directory}/{MAIN}")).unwrap().1 = before[original].1;
    assert!(!first_follow_inventory(&before, &aliased, WRITING));
    let mut wrong_mode = after;
    wrong_mode.get_mut(&directory).unwrap().2 = libc::S_IFDIR | 0o755;
    assert!(!first_follow_inventory(&before, &wrong_mode, WRITING));
}

#[test]
fn the_second_follow_appends_to_the_same_company_pair_only() {
    let before = followed(&inventory(), WRITING);
    let main = format!("{WRITING}/{NAMESPACE}/{MAIN}");
    let journal = format!("{WRITING}/{NAMESPACE}/{JOURNAL}");
    let mut after = before.clone();
    after.get_mut(&main).unwrap().3 = "c".repeat(64);
    after.get_mut(&journal).unwrap().3 = "d".repeat(64);
    assert!(second_follow_inventory(&before, &after, WRITING));
    assert!(!second_follow_inventory(&before, &before, WRITING));
    assert!(!second_follow_inventory(&before, &after, REGISTRY));

    let mut replaced = after.clone();
    replaced.get_mut(&journal).unwrap().1 += 1;
    assert!(!second_follow_inventory(&before, &replaced, WRITING));

    let mut unrelated = after.clone();
    unrelated.get_mut("profile/goal-agent.sqlite3").unwrap().3 = "e".repeat(64);
    assert!(!second_follow_inventory(&before, &unrelated, WRITING));

    let mut extra = after;
    extra.insert(format!("{main}-wal"), before[&journal].clone());
    assert!(!second_follow_inventory(&before, &extra, WRITING));
}
