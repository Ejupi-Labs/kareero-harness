use super::super::schema::{self, StoreVersion};
use super::*;
use crate::saved_goal_entries::CompanyLabel;
use private_sqlite::{
    PreparedPair, PreparedPairCustody, PreparedPairResult, PreparedPairUse, PrivateStore,
    read_prepared_pair, write_prepared_pair,
};
use std::{
    fs::{self, File, OpenOptions},
    os::{
        fd::AsFd,
        unix::fs::{OpenOptionsExt, PermissionsExt},
    },
};

fn document() -> Document {
    Document {
        file_version_id: Uuid::new_v4(),
        filename: "Synthetic CV.pdf".to_owned(),
        format: "pdf".to_owned(),
        content_digest: "a".repeat(64),
    }
}

#[test]
fn introduction_and_selected_version_are_literal_and_closed() {
    assert!(valid_introduction("  First line.\n\nSecond line.  "));
    assert!(valid_introduction(&"é".repeat(2048)));
    for rejected in [
        " \n",
        "line\r\nline",
        "line\ttext",
        "left\u{202e}right",
        "line\u{0000}",
        "a\u{2069}",
        "line\u{2028}line",
        "\u{200b}\u{feff}",
    ] {
        assert!(!valid_introduction(rejected));
    }
    assert!(!valid_introduction(&"é".repeat(2049)));
    let cv = document();
    assert!(cv.valid());
    let mut changed = cv.clone();
    changed.file_version_id = Uuid::new_v4();
    assert!(changed != cv && changed.valid());
    changed.content_digest = "A".repeat(64);
    assert!(!changed.valid());
    let mut changed = cv;
    changed.filename = "../Synthetic CV.pdf".to_owned();
    assert!(!changed.valid());
}

#[test]
fn earlier_revision_cursor_is_exclusive_and_cannot_cross_the_head() {
    let first = page_revisions(7, None).unwrap().collect::<Vec<_>>();
    assert_eq!(first, [7, 6, 5, 4, 3]);
    let next = page_revisions(7, first.last().copied())
        .unwrap()
        .collect::<Vec<_>>();
    assert_eq!(next, [2, 1]);
    assert!(page_revisions(0, None).unwrap().next().is_none());
    assert!(page_revisions(7, Some(0)).is_err());
    assert!(page_revisions(7, Some(8)).is_err());
}

struct Pair {
    temp: tempfile::TempDir,
    root: File,
    shelf: File,
    main: File,
    journal: File,
    read_journal: File,
}

impl Pair {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        fs::set_permissions(temp.path(), fs::Permissions::from_mode(0o700)).unwrap();
        let dir = temp.path().join("shelf");
        fs::create_dir(&dir).unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
        for name in ["draft.sqlite3", "draft.sqlite3-journal"] {
            OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(dir.join(name))
                .unwrap();
        }
        let journal = OpenOptions::new()
            .read(true)
            .write(true)
            .open(dir.join("draft.sqlite3-journal"))
            .unwrap();
        Self {
            root: File::open(temp.path()).unwrap(),
            shelf: File::open(&dir).unwrap(),
            main: OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_PATH | libc::O_NOFOLLOW)
                .open(dir.join("draft.sqlite3"))
                .unwrap(),
            journal,
            read_journal: File::open(dir.join("draft.sqlite3-journal")).unwrap(),
            temp,
        }
    }

    fn passive(&self) -> PreparedPair<'_> {
        PreparedPair {
            journal: self.read_journal.as_fd(),
            ..self.prepared()
        }
    }

    fn prepared(&self) -> PreparedPair<'_> {
        PreparedPair {
            main: PrivateStore {
                root_path: self.temp.path(),
                root: self.root.as_fd(),
                directory_name: "shelf",
                directory: self.shelf.as_fd(),
                leaf_name: "draft.sqlite3",
                leaf: self.main.as_fd(),
            },
            journal: self.journal.as_fd(),
        }
    }
}

impl PreparedPairCustody for Pair {
    fn originals_current(&self, _: PreparedPairUse) -> bool {
        true
    }
}

#[test]
fn exact_optional_table_and_keys_do_not_accept_a_similar_definition() {
    for version in [StoreVersion::Original, StoreVersion::Openings] {
        let fixture = Pair::new();
        let company = Uuid::new_v4();
        let goal = Uuid::new_v4();
        let draft = Request {
            request: Uuid::new_v4(),
            expected_head: 0,
            document: document(),
            introduction: "Fixture".into(),
        };
        let supported =
            version == StoreVersion::Original || cfg!(feature = "verified-employer-openings");
        assert!(matches!(
            write_prepared_pair(fixture.prepared(), &fixture, |rows| {
                schema::test_layout(rows, version)?;
                assert!(schema::require(rows).is_ok() == supported);
                assert!(!has_table(rows)?);
                rows.execute(DEFINITION, [])?;
                assert!(qualify_extension(rows).is_err());
                rows.execute("INSERT INTO followed_company_identities VALUES (?1,'Synthetic company','company.invalid',NULL,'fixture')", [company.as_bytes()])?;
                let linked = association(rows, goal, company)?;
                seed_revision(rows, goal, &linked, &draft)?;
                assert!(qualify_extension(rows)?);
                assert!(schema::require(rows).is_ok() == supported);
                Ok(())
            }),
            PreparedPairResult::CommittedCandidate(())
        ));
        read_prepared_pair(fixture.passive(), &fixture, |rows| {
            assert!(qualify_extension(rows)?);
            assert!(schema::require(rows).is_ok() == supported);
            Ok(())
        })
        .unwrap();
    }

    let substituted = Pair::new();
    assert!(matches!(
        write_prepared_pair(substituted.prepared(), &substituted, |rows| {
            schema::test_layout(rows, StoreVersion::Original)?;
            rows.execute(
                "CREATE TABLE followed_company_open_applications (request TEXT PRIMARY KEY) STRICT",
                [],
            )?;
            assert!(qualify_extension(rows).is_err());
            assert!(schema::require(rows).is_err());
            Ok(())
        }),
        PreparedPairResult::CommittedCandidate(())
    ));
}

fn association(rows: &PreparedRows<'_>, goal: Uuid, company: Uuid) -> Result<ScopedAssociation> {
    let id = Uuid::new_v4();
    let current = Uuid::new_v4();
    rows.execute(
        "INSERT INTO followed_company_follows VALUES (?1,?2,?3,'fixture',?4,?4,'confirmed')",
        params![
            id.as_bytes(),
            goal.as_bytes(),
            company.as_bytes(),
            current.as_bytes()
        ],
    )?;
    rows.execute("INSERT INTO followed_company_observations VALUES
        (?1,?2,?3,'fixture','fixture','fixture',0,NULL,'fixture',?4,'fixture',NULL,NULL,NULL,NULL,?4)",
        params![current.as_bytes(), id.as_bytes(), company.as_bytes(), &[1u8; 32]])?;
    Ok(ScopedAssociation {
        id,
        company,
        current,
        status: "confirmed".into(),
        label: CompanyLabel {
            name: "Synthetic company".into(),
            official_domain: "company.invalid".into(),
            qualifier: None,
        },
    })
}

fn seed_revision(
    rows: &PreparedRows<'_>,
    goal: Uuid,
    linked: &ScopedAssociation,
    request: &Request,
) -> Result<()> {
    let selected = &request.document;
    rows.execute("INSERT INTO followed_company_open_applications VALUES(?1,?2,?3,?4,?5,?6,?7,123,?8,?9,?10,?11,?12)",
        params![request.request.as_bytes(), goal.as_bytes(), linked.company.as_bytes(), linked.id.as_bytes(),
            linked.current.as_bytes(), &[1u8; 32], request.expected_head + 1, selected.file_version_id.as_bytes(),
            selected.filename, selected.format, selected.content_digest, request.introduction])?;
    Ok(())
}

#[test]
fn a_prior_request_keeps_its_exact_version_when_the_scoped_head_advances() {
    let fixture = Pair::new();
    let company = Uuid::new_v4();
    let goal = Uuid::new_v4();
    let other_goal = Uuid::new_v4();
    let original = Request {
        request: Uuid::new_v4(),
        expected_head: 0,
        document: document(),
        introduction: "  First\nline.  ".into(),
    };
    let later = Request {
        request: Uuid::new_v4(),
        expected_head: 1,
        document: document(),
        introduction: "Later".into(),
    };
    let PreparedPairResult::CommittedCandidate((linked, other_linked)) = write_prepared_pair(
        fixture.prepared(),
        &fixture,
        |rows| {
            schema::test_layout(rows, StoreVersion::Original)?;
            rows.execute("INSERT INTO followed_company_identities VALUES (?1,'Synthetic company','company.invalid',NULL,'fixture')", [company.as_bytes()])?;
            let linked = association(rows, goal, company)?;
            let other_linked = association(rows, other_goal, company)?;
            assert_eq!(association_head(rows, goal, &linked)?, 0);
            rows.execute(DEFINITION, [])?;
            seed_revision(rows, goal, &linked, &original)?;
            seed_revision(rows, goal, &linked, &later)?;
            assert!(seed_revision(rows, other_goal, &other_linked, &original).is_err());
            assert!(
                seed_revision(
                    rows,
                    other_goal,
                    &linked,
                    &Request {
                        request: Uuid::new_v4(),
                        ..original.clone()
                    }
                )
                .is_err()
            );
            assert!(qualify_extension(rows)?);
            Ok((linked, other_linked))
        },
    ) else {
        panic!("the scoped fixture did not commit")
    };
    read_prepared_pair(fixture.passive(), &fixture, |rows| {
        let head = association_head(rows, goal, &linked)?;
        assert_eq!(head, 2);
        assert_ne!(head, original.expected_head);
        assert_eq!(association_head(rows, other_goal, &other_linked)?, 0);
        let stored = by_request(rows, original.request)?.ok_or(PrivateStoreUnavailable)?;
        assert!(stored.matches_request(&original, linked.current, [1; 32]));
        assert!(!stored.matches_request(&original, other_linked.current, [1; 32]));
        assert!(!stored.matches_request(&original, linked.current, [2; 32]));
        let changed_version = Request {
            document: later.document.clone(),
            ..original.clone()
        };
        assert!(!stored.matches_request(&changed_version, linked.current, [1; 32]));
        assert!(by_request(rows, Uuid::new_v4())?.is_none());
        Ok(())
    })
    .unwrap();
}
