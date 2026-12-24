use super::*;
use crate::{
    applicant_enrollment_bootstrap::linux::company_shelf::{
        CompanyReaderCut, arm_company_reader_close_cut, company_reader_close_counts,
        company_reader_close_cut_consumed, company_reader_counts,
    },
    goal_store::GoalStore,
    goals::CreateGoalInput,
    saved_goal_entries::assert_company_shelf_wire,
};
use serde_json::json;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};

const MAIN: &str = "followed-companies.sqlite3";
const JOURNAL: &str = "followed-companies.sqlite3-journal";

fn bytes(encoded: &str) -> Vec<u8> {
    encoded
        .as_bytes()
        .chunks_exact(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect()
}

fn fixture_chain(
    mut frame: Frame,
    ready: Option<&CompanyPairFixture>,
) -> (Vec<u8>, Vec<[u8; 32]>, Vec<Frame>) {
    let events = [
        "migration_started",
        "migration_settled",
        "provisioning_started",
        "directory_created",
        "main_created",
        "journal_created",
        "ready",
    ];
    let mut extension = Vec::new();
    let mut heads = Vec::new();
    let mut frames = Vec::new();
    let provisioning = Uuid::new_v4().simple().to_string();
    for (offset, event) in events
        .into_iter()
        .enumerate()
        .take(if ready.is_some() { 7 } else { 2 })
    {
        frame.seq = (offset + 1) as u8;
        frame.event = event;
        if offset == 2 {
            frame.provisioning_operation = Some(provisioning.clone());
            frame.provisioning_intent = Some(hex(&[73; 32]));
        }
        if offset == 3 {
            frame.directory = Some(ready.unwrap().directory_original.clone());
        }
        if offset == 4 {
            frame.main = Some(ready.unwrap().main_original.clone());
        }
        if offset == 5 {
            frame.journal = Some(ready.unwrap().journal_original.clone());
            frame.store_schema = Some(1);
            frame.store_scope = Some(hex(&ready.unwrap().scope));
        }
        let framed = frame_bytes(&frame);
        let mut digest = Sha256::new();
        digest.update(b"kareero-company-lifecycle-frame-v1\0");
        digest.update(bytes(&frame.previous));
        digest.update(&framed);
        let head: [u8; 32] = digest.finalize().into();
        heads.push(head);
        frames.push(frame.clone());
        extension.extend(framed);
        frame.previous = hex(&head);
    }
    (extension, heads, frames)
}

pub(super) fn matched_never_used(config: &Path, location: &Path, initial: &Frame, prefix: &[u8]) {
    let registry = reserved_child(config, location);
    fixture_registry_edit(&registry, &fixture_registry_definition());
    let (extension, heads, frames) = fixture_chain(initial.clone(), None);
    write_extension(
        &config
            .join("applicant-enrollment")
            .join("applicant-preparation.log"),
        prefix,
        &extension,
    );
    fixture_registry_row(&registry, &frames[1], heads[0], "never_used");
}

fn fixture_registry_row(registry: &Path, frame: &Frame, head: [u8; 32], phase: &str) {
    let main = registry.join("applicant-registry.sqlite3");
    let journal = registry.join("applicant-registry.sqlite3-journal");
    let witness = |path: &Path| ObjectWitness::original(&File::open(path).unwrap(), false).unwrap();
    let before = (witness(&main), witness(&journal));
    let connection =
        rusqlite::Connection::open_with_flags(&main, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)
            .unwrap();
    let mode: String = connection
        .query_row("PRAGMA journal_mode=PERSIST", [], |row| row.get(0))
        .unwrap();
    assert_eq!(mode, "persist");
    let blob =
        |value: &Option<ObjectWitness>| value.as_ref().map(|w| serde_json::to_vec(w).unwrap());
    let optional_hex = |value: &Option<String>| value.as_deref().map(bytes);
    connection
        .execute_batch("BEGIN IMMEDIATE; DELETE FROM applicant_followed_companies;")
        .unwrap();
    connection.execute(
        "INSERT INTO applicant_followed_companies VALUES (1,1,?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21)",
        rusqlite::params![phase,head.as_slice(), bytes(&frame.applicant), bytes(&frame.enrollment), bytes(&frame.selection), bytes(&frame.enrollment_operation),
            bytes(&frame.original_control_digest), bytes(&frame.settlement_digest), bytes(&frame.registry_scope), bytes(&frame.writing_child),
            serde_json::to_vec(&frame.writing_root).unwrap(), bytes(&frame.namespace), bytes(&frame.migration_operation), bytes(&frame.migration_intent),
            optional_hex(&frame.provisioning_operation), optional_hex(&frame.provisioning_intent), blob(&frame.directory), blob(&frame.main), blob(&frame.journal),
            frame.store_schema, optional_hex(&frame.store_scope)],
    ).unwrap();
    connection.execute_batch("COMMIT").unwrap();
    connection.close().unwrap();
    assert_eq!((witness(&main), witness(&journal)), before);
}

struct CompanyPairFixture {
    directory: PathBuf,
    directory_original: ObjectWitness,
    main_original: ObjectWitness,
    journal_original: ObjectWitness,
    scope: [u8; 32],
}

impl CompanyPairFixture {
    fn create(root: PathBuf, initial: &Frame) -> Self {
        let directory = root.join(format!("followed-companies-{}", initial.namespace));
        fs::DirBuilder::new()
            .mode(0o700)
            .create(&directory)
            .unwrap();
        for name in [MAIN, JOURNAL] {
            fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .mode(0o600)
                .open(directory.join(name))
                .unwrap()
                .sync_all()
                .unwrap();
        }
        let directory_original =
            ObjectWitness::original(&File::open(&directory).unwrap(), true).unwrap();
        let main_original =
            ObjectWitness::original(&File::open(directory.join(MAIN)).unwrap(), false).unwrap();
        let journal_original =
            ObjectWitness::original(&File::open(directory.join(JOURNAL)).unwrap(), false).unwrap();
        let scope_bytes = serde_json::to_vec(&(
            &initial.original_control_digest,
            &initial.settlement_digest,
            &initial.registry_scope,
            &initial.applicant,
            &initial.enrollment,
            &initial.writing_child,
            &initial.writing_root,
            &initial.namespace,
            &directory_original,
            &main_original,
            &journal_original,
        ))
        .unwrap();
        let mut scope = Sha256::new();
        scope.update(b"kareero-followed-companies-store-v1\0");
        scope.update(scope_bytes);
        Self {
            directory,
            directory_original,
            main_original,
            journal_original,
            scope: scope.finalize().into(),
        }
    }

    // Controlled fixture production is deliberately separate from the
    // production prepared-pair reader. The exact original objects are
    // retained and independently compared around each synthetic write.
    fn write(&self, effect: impl FnOnce(&rusqlite::Transaction<'_>) -> rusqlite::Result<()>) {
        self.write_fixture(true, effect);
    }

    fn write_fixture(
        &self,
        foreign_keys: bool,
        effect: impl FnOnce(&rusqlite::Transaction<'_>) -> rusqlite::Result<()>,
    ) {
        assert!(self.originals_current());
        let main = self.directory.join(MAIN);
        let mut connection = rusqlite::Connection::open_with_flags(
            main,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE,
        )
        .unwrap();
        let mode: String = connection
            .query_row("PRAGMA journal_mode=PERSIST", [], |row| row.get(0))
            .unwrap();
        assert_eq!(mode, "persist");
        connection
            .pragma_update(None, "foreign_keys", foreign_keys)
            .unwrap();
        let transaction = connection
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .unwrap();
        effect(&transaction).unwrap();
        transaction.commit().unwrap();
        connection.close().unwrap();
        assert!(self.originals_current());
    }

    fn initialize(&self, initial: &Frame) {
        let written = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../specs/follow-companies/contracts/company-shelf-reader.md"
        ));
        self.write(|rows| {
            let definitions: Vec<_> = written.split("```sql\n").skip(1).filter_map(|block| {
                let (sql, _) = block.split_once("\n```")?;
                (sql.starts_with("CREATE TABLE followed_company_") || sql.starts_with("CREATE UNIQUE INDEX followed_company_")).then_some(sql)
            }).collect();
            assert_eq!(definitions.len(), 6);
            for statement in definitions { rows.execute(statement, [])?; }
            rows.execute("INSERT INTO followed_company_store VALUES (1,'kareero-followed-companies',1,?1,?2,?3)", rusqlite::params![self.scope.as_slice(), bytes(&initial.applicant), bytes(&initial.enrollment)])?;
            Ok(())
        });
    }
    fn originals_current(&self) -> bool {
        let check = |path: &Path, directory: bool, expected: &ObjectWitness| {
            File::open(path)
                .ok()
                .and_then(|file| ObjectWitness::original(&file, directory).ok())
                .as_ref()
                == Some(expected)
        };
        check(&self.directory, true, &self.directory_original)
            && check(&self.directory.join(MAIN), false, &self.main_original)
            && check(&self.directory.join(JOURNAL), false, &self.journal_original)
    }
}

#[derive(Serialize)]
struct Proof<'a> {
    version: u8,
    name: &'a str,
    official_domain: &'a str,
    qualifier: Option<&'a str>,
    publisher: &'a str,
    source_authority: &'a str,
    jurisdiction: Option<&'a str>,
    organization_identifier: Option<&'a str>,
    corroboration: &'a str,
}

fn fixture_follow(
    rows: &rusqlite::Transaction<'_>,
    goal: Uuid,
    name: &str,
    domain: &str,
) -> rusqlite::Result<(Uuid, [u8; 32])> {
    fixture_follow_qualified(rows, goal, name, domain, None)
}

fn fixture_follow_qualified(
    rows: &rusqlite::Transaction<'_>,
    goal: Uuid,
    name: &str,
    domain: &str,
    qualifier: Option<&str>,
) -> rusqlite::Result<(Uuid, [u8; 32])> {
    let company = Uuid::new_v4();
    let association = Uuid::new_v4();
    let observation = Uuid::new_v4();
    let request = Uuid::new_v4();
    let proof = serde_json::to_string(&Proof {
        version: 1,
        name,
        official_domain: domain,
        qualifier,
        publisher: name,
        source_authority: "synthetic-official-source",
        jurisdiction: None,
        organization_identifier: None,
        corroboration: "Controlled attributable company fixture",
    })
    .unwrap();
    let source_url = format!("https://{domain}/company");
    let excerpt = "Synthetic official company statement";
    let body_digest = [19; 32];
    let evidence = serde_json::to_vec(&(
        observation.simple().to_string(),
        association.simple().to_string(),
        company.simple().to_string(),
        &source_url,
        &source_url,
        name,
        1_700_000_000i64,
        None::<String>,
        excerpt,
        hex(&body_digest),
        &proof,
        None::<String>,
        None::<String>,
        None::<String>,
        None::<String>,
    ))
    .unwrap();
    let mut digest = Sha256::new();
    digest.update(b"kareero-company-observation-v1\0");
    digest.update(evidence);
    let digest: [u8; 32] = digest.finalize().into();
    rows.execute(
        "INSERT INTO followed_company_identities VALUES (?1,?2,?3,?4,?5)",
        rusqlite::params![
            company.as_bytes().as_slice(),
            name,
            domain,
            qualifier,
            proof
        ],
    )?;
    rows.execute("INSERT INTO followed_company_follows VALUES (?1,?2,?3,'Synthetic private reason',?4,?4,'confirmed')", rusqlite::params![association.as_bytes().as_slice(), goal.as_bytes().as_slice(), company.as_bytes().as_slice(), observation.as_bytes().as_slice()])?;
    rows.execute("INSERT INTO followed_company_observations VALUES (?1,?2,?3,?4,?4,?5,1700000000,NULL,?6,?7,?8,NULL,NULL,NULL,NULL,?9)", rusqlite::params![observation.as_bytes().as_slice(), association.as_bytes().as_slice(), company.as_bytes().as_slice(), source_url, name, excerpt, body_digest.as_slice(), proof, digest.as_slice()])?;
    rows.execute(
        "INSERT INTO followed_company_follow_outcomes VALUES (?1,?2,?3,?4,?5,?6,'saved')",
        rusqlite::params![
            request.as_bytes().as_slice(),
            goal.as_bytes().as_slice(),
            company.as_bytes().as_slice(),
            association.as_bytes().as_slice(),
            observation.as_bytes().as_slice(),
            [77u8; 32].as_slice()
        ],
    )?;
    Ok((observation, digest))
}

fn fixture_distinct_current(
    rows: &rusqlite::Transaction<'_>,
    reviewed: Uuid,
) -> rusqlite::Result<Uuid> {
    let (association, company, url, publisher, proof): (Vec<u8>, Vec<u8>, String, String, String) =
        rows.query_row("SELECT association,company,source_url,publisher,source_proof FROM followed_company_observations WHERE id=?1",
            [reviewed.as_bytes().as_slice()], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?)))?;
    let current = Uuid::new_v4();
    let excerpt = "Synthetic independent later company statement";
    let body = [39; 32];
    let digest_for = |raw: &str| {
        let canonical = serde_json::to_vec(&(
            current.simple().to_string(),
            hex(&association),
            hex(&company),
            &url,
            &url,
            &publisher,
            1_700_000_001i64,
            None::<String>,
            excerpt,
            hex(&body),
            raw,
            None::<String>,
            None::<String>,
            None::<String>,
            None::<String>,
        ))
        .unwrap();
        let mut digest = Sha256::new();
        digest.update(b"kareero-company-observation-v1\0");
        digest.update(canonical);
        <[u8; 32]>::from(digest.finalize())
    };
    let valid = digest_for(&proof);
    rows.execute("INSERT INTO followed_company_observations VALUES (?1,?2,?3,?4,?4,?5,1700000001,NULL,?6,?7,?8,NULL,NULL,NULL,NULL,?9)",
        rusqlite::params![current.as_bytes().as_slice(), association, company, url, publisher, excerpt, body.as_slice(), proof, valid.as_slice()])?;
    rows.execute(
        "UPDATE followed_company_follows SET current_observation=?1 WHERE reviewed_observation=?2",
        rusqlite::params![
            current.as_bytes().as_slice(),
            reviewed.as_bytes().as_slice()
        ],
    )?;
    Ok(current)
}

#[test]
fn original_company_reader_requires_reconciled_lifecycle_and_current_goal() {
    let Some((location, config)) = isolated_application_paths() else {
        return;
    };
    let receipt = confirm_with_original_writing(&location, &config);
    let native = FirstApplicantAuthority::new(config.clone());
    let [first, second, empty] = std::array::from_fn(|_| {
        let id = Uuid::new_v4();
        GoalStore::new(&location)
            .create_goal(CreateGoalInput {
                id: id.to_string(),
                title: "Synthetic namesake".into(),
                aim: None,
            })
            .unwrap();
        id
    });
    let (_, prefix) = original_bytes(&config);
    let control = config
        .join("applicant-enrollment")
        .join("applicant-preparation.log");
    let registry = reserved_child(&config, &location);
    let initial = start_frame(&config, &location);
    let writing = registry.join(format!("applicant-writing-{}", initial.writing_child));
    let check = |goal, outcome, eligible| {
        assert_company_shelf_wire(&location, &native, goal, outcome, eligible)
    };
    let unavailable = json!({"status":"unavailable"});
    let empty_wire = json!({"status":"empty"});
    // Positive original eligibility stays internal until source and writer review.
    check(first, unavailable.clone(), true);
    let stray = writing.join(format!("followed-companies-{}", Uuid::new_v4().simple()));
    fs::DirBuilder::new().mode(0o700).create(&stray).unwrap();
    check(first, unavailable.clone(), false);
    fs::remove_dir(&stray).unwrap();

    fixture_registry_edit(&registry, &fixture_registry_definition());
    check(first, unavailable.clone(), false);
    let (migration, heads, frames) = fixture_chain(initial.clone(), None);
    write_extension(&control, &prefix, &frame_bytes(&frames[0]));
    check(first, unavailable.clone(), false);
    write_extension(&control, &prefix, &migration);
    check(first, unavailable.clone(), false);
    fixture_registry_row(&registry, &frames[1], heads[0], "never_used");
    check(first, empty_wire.clone(), false);

    let pair = CompanyPairFixture::create(writing, &initial);
    check(first, unavailable.clone(), false);
    pair.initialize(&initial);
    let (extension, heads, frames) = fixture_chain(initial.clone(), Some(&pair));
    fixture_registry_row(&registry, &frames[6], heads[5], "ready");
    let incomplete: Vec<u8> = frames[..6].iter().flat_map(frame_bytes).collect();
    write_extension(&control, &prefix, &incomplete);
    check(first, unavailable.clone(), false);
    write_extension(&control, &prefix, &extension);
    check(first, empty_wire.clone(), false);

    pair.write(|rows| {
        fixture_follow(rows, first, "Alder Works", "rail.test")?;
        fixture_follow(rows, second, "Alder Works", "hospitality.test")?;
        Ok(())
    });
    let snapshot = || {
        [
            control.clone(),
            registry.join("applicant-registry.sqlite3"),
            registry.join("applicant-registry.sqlite3-journal"),
            pair.directory.join(MAIN),
            pair.directory.join(JOURNAL),
        ]
        .map(|file| fs::read(file).unwrap())
    };
    let before = snapshot();
    let label = |domain| json!({"status":"available","companies":[{"name":"Alder Works","officialDomain":domain,"qualifier":null}]});
    let counts = company_reader_counts();
    let closes = company_reader_close_counts();
    check(first, label("rail.test"), false);
    assert_eq!(
        std::array::from_fn::<_, 3, _>(|i| company_reader_counts()[i] - counts[i]),
        [2; 3]
    );
    assert_eq!(
        std::array::from_fn::<_, 6, _>(|i| company_reader_close_counts()[i] - closes[i]),
        [2; 6]
    );
    check(second, label("hospitality.test"), false);
    check(empty, empty_wire, false);
    assert_eq!(snapshot(), before);

    for cut in [
        CompanyReaderCut::BeforeClose,
        CompanyReaderCut::AfterClose,
        CompanyReaderCut::FinalOriginal,
    ] {
        arm_company_reader_close_cut(cut, pair.directory.join(MAIN));
        check(first, unavailable.clone(), false);
        assert!(company_reader_close_cut_consumed());
        assert_eq!(snapshot(), before);
    }

    fixture_registry_row(&registry, &frames[6], [91; 32], "ready");
    check(first, unavailable.clone(), false);
    assert_eq!(
        read_returning(&config, &location, |snapshot| snapshot.original).unwrap(),
        receipt
    );
    fixture_registry_row(&registry, &frames[6], heads[5], "ready");
    let journal = pair.directory.join(JOURNAL);
    let moved = pair.directory.join("original-journal");
    fs::rename(&journal, &moved).unwrap();
    check(first, unavailable.clone(), false);
    fs::copy(&moved, &journal).unwrap();
    check(first, unavailable.clone(), false);
    fs::remove_file(&journal).unwrap();
    fs::rename(&moved, &journal).unwrap();
    check(first, label("rail.test"), false);

    // A competing writer prevents a snapshot. The same unmodified originals
    // must work again after it releases the database.
    let before_busy = snapshot();
    let locked = rusqlite::Connection::open_with_flags(
        pair.directory.join(MAIN),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE,
    )
    .unwrap();
    locked.execute_batch("BEGIN EXCLUSIVE").unwrap();
    let counts = company_reader_counts();
    let closes = company_reader_close_counts();
    check(first, unavailable.clone(), false);
    assert_eq!(
        std::array::from_fn::<_, 3, _>(|i| company_reader_counts()[i] - counts[i]),
        [1, 0, 0]
    );
    assert_eq!(company_reader_close_counts(), closes);
    locked.execute_batch("ROLLBACK").unwrap();
    locked.close().unwrap();
    assert_eq!(snapshot(), before_busy);
    check(first, label("rail.test"), false);

    // Keep an earlier valid result in this exact goal. A missing original
    // receipt in the second record must withhold both after a guarded close.
    let mut added = None;
    pair.write(|rows| {
        let (original, _) = fixture_follow(rows, first, "Pine Rail", "pine.test")?;
        added = Some((original, fixture_distinct_current(rows, original)?));
        Ok(())
    });
    let (reviewed, later) = added.unwrap();
    let both = json!({"status":"available","companies":[
        {"name":"Alder Works","officialDomain":"rail.test","qualifier":null},
        {"name":"Pine Rail","officialDomain":"pine.test","qualifier":null}
    ]});
    let measure = |expected, reads| {
        let contents = snapshot();
        let counts = company_reader_counts();
        let closes = company_reader_close_counts();
        check(first, expected, false);
        assert_eq!(
            std::array::from_fn::<_, 3, _>(|i| company_reader_counts()[i] - counts[i]),
            [reads; 3]
        );
        assert_eq!(
            std::array::from_fn::<_, 6, _>(|i| company_reader_close_counts()[i] - closes[i]),
            [reads; 6]
        );
        assert!(pair.originals_current());
        assert_eq!(snapshot(), contents);
    };
    measure(both.clone(), 2);
    let mut saved = None;
    pair.write(|rows| {
        saved = Some(rows.query_row(
            "DELETE FROM followed_company_follow_outcomes
             WHERE original_observation=?1 AND outcome='saved'
             RETURNING request, company, association, intent_digest",
            [reviewed.as_bytes().as_slice()],
            |row| {
                Ok((
                    row.get::<_, Vec<u8>>(0)?,
                    row.get::<_, Vec<u8>>(1)?,
                    row.get::<_, Vec<u8>>(2)?,
                    row.get::<_, Vec<u8>>(3)?,
                ))
            },
        )?);
        Ok(())
    });
    measure(unavailable.clone(), 1);
    check(second, label("hospitality.test"), false);
    let (request, company, association, intent) = saved.unwrap();
    pair.write(|rows| {
        rows.execute(
            "INSERT INTO followed_company_follow_outcomes VALUES (?1,?2,?3,?4,?5,?6,'saved')",
            rusqlite::params![
                request,
                first.as_bytes().as_slice(),
                company,
                association,
                reviewed.as_bytes().as_slice(),
                intent
            ],
        )?;
        Ok(())
    });
    measure(both.clone(), 2);

    // A later Check can supply the current evidence, but an already-followed
    // reply always belongs to the reviewed observation of the winning save.
    let duplicate = Uuid::new_v4();
    pair.write(|rows| {
        rows.execute("INSERT INTO followed_company_follow_outcomes VALUES (?1,?2,?3,?4,?5,?6,'already_followed')",
            rusqlite::params![duplicate.as_bytes().as_slice(),first.as_bytes().as_slice(),company,association,reviewed.as_bytes().as_slice(),[81u8;32].as_slice()])?;
        Ok(())
    });
    measure(both.clone(), 2);
    let point_duplicate_at = |observation: Uuid| {
        pair.write(|rows| {
            assert_eq!(rows.execute(
                "UPDATE followed_company_follow_outcomes SET original_observation=?1 WHERE request=?2",
                rusqlite::params![observation.as_bytes().as_slice(),duplicate.as_bytes().as_slice()],
            )?,1);
            Ok(())
        });
    };
    point_duplicate_at(later);
    measure(unavailable, 1);
    point_duplicate_at(reviewed);
    measure(both, 2);

    let mut malformed = extension;
    malformed.push(0);
    write_extension(&control, &prefix, &malformed);
    assert!(read_returning(&config, &location, |_| ()).is_err());
    write_extension(&control, &prefix, &malformed[..malformed.len() - 1]);
    fixture_registry_edit(&registry, "CREATE TABLE unsupported (value INTEGER)");
    assert!(read_returning(&config, &location, |_| ()).is_err());
    println!("\nKAREERO_COMPANY_SHELF_CHECK reader scoped=1");
}
