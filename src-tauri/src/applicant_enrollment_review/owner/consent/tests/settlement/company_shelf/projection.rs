use super::*;
use crate::{
    applicant_enrollment_bootstrap::linux::company_shelf::{
        CompanyReaderCut, arm_company_reader_close_cut, company_reader_close_counts,
        company_reader_close_cut_consumed, company_reader_counts,
    },
    goal_store::GoalStore,
    goals::CreateGoalInput,
    saved_goal_entries::{assert_company_shelf_fresh_child, assert_company_shelf_wire},
};
use serde_json::{Value, json};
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
    ready: Option<(&CompanyPairFixture, &FixtureFollow)>,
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
            let (_, follow) = ready.unwrap();
            let intent = follow.intent(&frame, follow.request, ORIGINAL_REASON);
            frame.provisioning_intent = Some(hex(&fixture_digest(
                b"kareero-company-provisioning-v1",
                (
                    fixture_owner(&frame),
                    &frame.namespace,
                    &frame.migration_operation,
                    &frame.migration_intent,
                    &provisioning,
                    follow.goal.simple().to_string(),
                    follow.request.simple().to_string(),
                    hex(&intent),
                ),
            )));
        }
        if offset == 3 {
            frame.directory = Some(ready.unwrap().0.directory_original.clone());
        }
        if offset == 4 {
            frame.main = Some(ready.unwrap().0.main_original.clone());
        }
        if offset == 5 {
            frame.journal = Some(ready.unwrap().0.journal_original.clone());
            frame.store_schema = Some(1);
            frame.store_scope = Some(hex(&ready.unwrap().0.scope));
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

const ORIGINAL_REASON: &str = "Synthetic private reason · préparer la prochaine candidature";
const ORIGINAL_EXCERPT: &str = "Synthetic official company statement";
const LATER_EXCERPT: &str = "Synthetic independent later company statement";
const ORIGINAL_SEEN: i64 = 1_700_000_000;

fn fixture_owner(frame: &Frame) -> [&str; 8] {
    [
        &frame.applicant,
        &frame.enrollment,
        &frame.selection,
        &frame.enrollment_operation,
        &frame.original_control_digest,
        &frame.settlement_digest,
        &frame.registry_scope,
        &frame.writing_child,
    ]
}

// Produce the documented bytes independently from the production reader and
// binder. The raw synthetic body is the exact supplied page excerpt.
fn fixture_digest(tag: &[u8], fields: impl Serialize) -> [u8; 32] {
    let mut digest = Sha256::new();
    digest.update(tag);
    digest.update([0]);
    digest.update(serde_json::to_vec(&fields).unwrap());
    digest.finalize().into()
}

fn fixture_observation(
    url: &str,
    publisher: &str,
    observed: i64,
    excerpt: &str,
    proof: &str,
) -> [Value; 12] {
    [
        json!(url),
        json!(url),
        json!(publisher),
        json!(observed),
        Value::Null,
        json!(excerpt),
        json!(hex(&Sha256::digest(excerpt.as_bytes()))),
        json!(proof),
        Value::Null,
        Value::Null,
        Value::Null,
        Value::Null,
    ]
}

fn fixture_evidence(
    observation: Uuid,
    association: &str,
    company: &str,
    input: [Value; 12],
) -> [u8; 32] {
    let ids = [
        json!(observation.simple().to_string()),
        json!(association),
        json!(company),
    ];
    fixture_digest(
        b"kareero-company-observation-v1",
        ids.into_iter().chain(input).collect::<Vec<_>>(),
    )
}

struct FixtureFollow {
    goal: Uuid,
    company: Uuid,
    association: Uuid,
    observation: Uuid,
    request: Uuid,
    name: &'static str,
    domain: &'static str,
    source_url: String,
    proof: String,
}

impl FixtureFollow {
    fn new(goal: Uuid, name: &'static str, domain: &'static str) -> Self {
        let source_url = format!("https://{domain}/company");
        let proof = serde_json::to_string(&Proof {
            version: 1,
            name,
            official_domain: domain,
            qualifier: None,
            publisher: name,
            source_authority: &source_url,
            jurisdiction: None,
            organization_identifier: None,
            corroboration: "Controlled attributable company fixture",
        })
        .unwrap();
        Self {
            goal,
            company: Uuid::new_v4(),
            association: Uuid::new_v4(),
            observation: Uuid::new_v4(),
            request: Uuid::new_v4(),
            name,
            domain,
            source_url,
            proof,
        }
    }

    fn original(&self) -> [Value; 12] {
        fixture_observation(
            &self.source_url,
            self.name,
            ORIGINAL_SEEN,
            ORIGINAL_EXCERPT,
            &self.proof,
        )
    }

    fn intent(&self, frame: &Frame, request: Uuid, reason: &str) -> [u8; 32] {
        fixture_digest(
            b"kareero-company-follow-v1",
            (
                fixture_owner(frame),
                self.goal.simple().to_string(),
                request.simple().to_string(),
                reason,
                self.original(),
            ),
        )
    }

    fn insert(&self, rows: &rusqlite::Transaction<'_>, frame: &Frame) -> rusqlite::Result<()> {
        let evidence = fixture_evidence(
            self.observation,
            &self.association.simple().to_string(),
            &self.company.simple().to_string(),
            self.original(),
        );
        let body_digest = Sha256::digest(ORIGINAL_EXCERPT.as_bytes());
        let intent = self.intent(frame, self.request, ORIGINAL_REASON);
        rows.execute(
            "INSERT INTO followed_company_identities VALUES (?1,?2,?3,NULL,?4)",
            rusqlite::params![
                self.company.as_bytes().as_slice(),
                self.name,
                self.domain,
                self.proof
            ],
        )?;
        rows.execute(
            "INSERT INTO followed_company_follows VALUES (?1,?2,?3,?4,?5,?5,'confirmed')",
            rusqlite::params![
                self.association.as_bytes().as_slice(),
                self.goal.as_bytes().as_slice(),
                self.company.as_bytes().as_slice(),
                ORIGINAL_REASON,
                self.observation.as_bytes().as_slice()
            ],
        )?;
        rows.execute(
            "INSERT INTO followed_company_observations VALUES (?1,?2,?3,?4,?4,?5,?6,NULL,?7,?8,?9,NULL,NULL,NULL,NULL,?10)",
            rusqlite::params![self.observation.as_bytes().as_slice(), self.association.as_bytes().as_slice(), self.company.as_bytes().as_slice(), self.source_url, self.name, ORIGINAL_SEEN, ORIGINAL_EXCERPT, &body_digest[..], self.proof, evidence.as_slice()],
        )?;
        rows.execute(
            "INSERT INTO followed_company_follow_outcomes VALUES (?1,?2,?3,?4,?5,?6,'saved')",
            rusqlite::params![
                self.request.as_bytes().as_slice(),
                self.goal.as_bytes().as_slice(),
                self.company.as_bytes().as_slice(),
                self.association.as_bytes().as_slice(),
                self.observation.as_bytes().as_slice(),
                intent.as_slice()
            ],
        )?;
        Ok(())
    }

    fn identities(&self) -> [Uuid; 5] {
        [
            self.goal,
            self.company,
            self.association,
            self.observation,
            self.request,
        ]
    }
}

fn fixture_distinct_current(
    rows: &rusqlite::Transaction<'_>,
    reviewed: Uuid,
) -> rusqlite::Result<Uuid> {
    let (association, company, url, publisher, proof): (Vec<u8>, Vec<u8>, String, String, String) =
        rows.query_row("SELECT association,company,source_url,publisher,source_proof FROM followed_company_observations WHERE id=?1",
            [reviewed.as_bytes().as_slice()], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?)))?;
    let current = Uuid::new_v4();
    let observed = ORIGINAL_SEEN + 1;
    let body = Sha256::digest(LATER_EXCERPT.as_bytes());
    let valid = fixture_evidence(
        current,
        &hex(&association),
        &hex(&company),
        fixture_observation(&url, &publisher, observed, LATER_EXCERPT, &proof),
    );
    rows.execute("INSERT INTO followed_company_observations VALUES (?1,?2,?3,?4,?4,?5,?6,NULL,?7,?8,?9,NULL,NULL,NULL,NULL,?10)",
        rusqlite::params![current.as_bytes().as_slice(), association, company, url, publisher, observed, LATER_EXCERPT, &body[..], proof, valid.as_slice()])?;
    rows.execute(
        "UPDATE followed_company_follows SET current_observation=?1,check_status='changed' WHERE reviewed_observation=?2",
        rusqlite::params![
            current.as_bytes().as_slice(),
            reviewed.as_bytes().as_slice()
        ],
    )?;
    Ok(current)
}

#[test]
#[ignore = "needs an isolated account"]
fn original_company_reader_requires_reconciled_lifecycle_and_current_goal() {
    let (location, config) = isolated_application_paths();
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
    let mut initial = start_frame(&config, &location);
    let first_follow = FixtureFollow::new(first, "Alder Works", "rail.test");
    let other_goal_follow = FixtureFollow::new(second, "Alder Works", "hospitality.test");
    initial.migration_intent = hex(&fixture_digest(
        b"kareero-company-migration-v1",
        (
            fixture_owner(&initial),
            &initial.namespace,
            &initial.migration_operation,
            first.simple().to_string(),
            first_follow.request.simple().to_string(),
            hex(&first_follow.intent(&initial, first_follow.request, ORIGINAL_REASON)),
        ),
    ));
    let writing = registry.join(format!("applicant-writing-{}", initial.writing_child));
    let check = |goal, outcome, eligible| {
        assert_company_shelf_wire(&location, &native, goal, outcome, eligible)
    };
    let unavailable = json!({"status":"unavailable"});
    // The log, the registry and the files can be read and do not belong together.
    let unusable = json!({"status":"unusable"});
    let empty_wire = json!({"status":"empty"});
    check(first, json!({"status":"first_review"}), true);
    let stray = writing.join(format!("followed-companies-{}", Uuid::new_v4().simple()));
    fs::DirBuilder::new().mode(0o700).create(&stray).unwrap();
    check(first, unavailable.clone(), false);
    fs::remove_dir(&stray).unwrap();

    fixture_registry_edit(&registry, &fixture_registry_definition());
    check(first, unavailable.clone(), false);
    let (migration, heads, frames) = fixture_chain(initial.clone(), None);
    write_extension(&control, &prefix, &frame_bytes(&frames[0]));
    check(first, unusable.clone(), false);
    write_extension(&control, &prefix, &migration);
    check(first, unusable.clone(), false);
    fixture_registry_row(&registry, &frames[1], heads[0], "never_used");
    check(first, empty_wire.clone(), false);

    let pair = CompanyPairFixture::create(writing, &initial);
    check(first, unusable.clone(), false);
    pair.initialize(&initial);
    let (extension, heads, frames) = fixture_chain(initial.clone(), Some((&pair, &first_follow)));
    fixture_registry_row(&registry, &frames[6], heads[5], "ready");
    let incomplete: Vec<u8> = frames[..6].iter().flat_map(frame_bytes).collect();
    write_extension(&control, &prefix, &incomplete);
    check(first, unusable.clone(), false);
    write_extension(&control, &prefix, &extension);
    check(first, empty_wire.clone(), false);

    pair.write(|rows| {
        first_follow.insert(rows, &initial)?;
        other_goal_follow.insert(rows, &initial)?;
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
    check(first, unusable.clone(), false);
    assert_eq!(
        read_returning(&config, &location, |snapshot| snapshot.original).unwrap(),
        receipt
    );
    fixture_registry_row(&registry, &frames[6], heads[5], "ready");
    let journal = pair.directory.join(JOURNAL);
    let moved = pair.directory.join("original-journal");
    fs::rename(&journal, &moved).unwrap();
    check(first, unusable.clone(), false);
    fs::copy(&moved, &journal).unwrap();
    check(first, unusable.clone(), false);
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
    let added = FixtureFollow::new(first, "Pine Rail", "pine.test");
    let reviewed = added.observation;
    let mut later = None;
    pair.write(|rows| {
        added.insert(rows, &initial)?;
        later = Some(fixture_distinct_current(rows, reviewed)?);
        Ok(())
    });
    let later = later.unwrap();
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
    let mut retained_ids = [
        &initial.applicant,
        &initial.enrollment,
        &initial.selection,
        &initial.enrollment_operation,
        &initial.writing_child,
        &initial.namespace,
        &initial.migration_operation,
        frames[6].provisioning_operation.as_ref().unwrap(),
    ]
    .map(|value| Uuid::parse_str(value).unwrap())
    .to_vec();
    retained_ids.extend(first_follow.identities());
    retained_ids.extend(other_goal_follow.identities());
    retained_ids.extend(added.identities());
    retained_ids.push(later);
    let source = |at, excerpt| {
        json!({
            "name": "Pine Rail",
            "officialDomain": "pine.test",
            "qualifier": null,
            "publisher": "Pine Rail",
            "sourceUrl": "https://pine.test/company",
            "finalUrl": "https://pine.test/company",
            "observedAt": at,
            "publisherDate": null,
            "excerpt": excerpt,
            "channel": null
        })
    };
    let original = source(ORIGINAL_SEEN, ORIGINAL_EXCERPT);
    let current = source(ORIGINAL_SEEN + 1, LATER_EXCERPT);
    let detail = json!({
        "company": {"name": "Pine Rail", "officialDomain": "pine.test", "qualifier": null},
        "reason": ORIGINAL_REASON,
        "original": original,
        "current": current,
        "checkStatus": "changed",
        "history": [original],
        "more": null
    });
    let before_fresh = snapshot();
    assert_company_shelf_fresh_child(
        &location,
        &native,
        first,
        both.clone(),
        &retained_ids,
        &detail,
    );
    assert_eq!(snapshot(), before_fresh);

    // Every positive row depends on its original confirmed input, even
    // when the same company, request and later observation remain present.
    let set_intent =
        |intent: [u8; 32]| {
            pair.write(|rows| {
                assert_eq!(rows.execute(
                "UPDATE followed_company_follow_outcomes SET intent_digest=?1 WHERE request=?2",
                rusqlite::params![intent.as_slice(), added.request.as_bytes().as_slice()],
            )?, 1);
                Ok(())
            });
        };
    set_intent(added.intent(&initial, added.request, "Synthetic different reason"));
    measure(unavailable.clone(), 1);
    set_intent(added.intent(&initial, added.request, ORIGINAL_REASON));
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
    let duplicate_intent = added.intent(&initial, duplicate, "Synthetic later deliberate follow");
    pair.write(|rows| {
        rows.execute("INSERT INTO followed_company_follow_outcomes VALUES (?1,?2,?3,?4,?5,?6,'already_followed')",
            rusqlite::params![duplicate.as_bytes().as_slice(),first.as_bytes().as_slice(),company,association,reviewed.as_bytes().as_slice(),duplicate_intent.as_slice()])?;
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
