use super::*;
use crate::{
    applicant_enrollment_bootstrap::linux::{
        anchor::{with_original_company_writer, write_company_follow},
        company_consent::{
            ConfirmedFollow, FollowInput, OwnerBinding, ReviewedChannel, ReviewedObservation,
        },
        company_lifecycle::ReadyShelf,
        company_shelf::follow::{self, FollowOutcome, FollowReceipt},
    },
    goal_store::GoalStore,
    goals::CreateGoalInput,
};
use private_sqlite::{PreparedRows, PrivateStoreUnavailable};
use serde_json::json;
use std::cell::Cell;

const PROOF: &str = r#"{"version":1,"name":"Alder Works","official_domain":"alder.example","qualifier":null,"publisher":"Alder Works","source_authority":"https://alder.example/works","jurisdiction":null,"organization_identifier":null,"corroboration":"Alder Works official company information"}"#;
const URL: &str = "https://alder.example/works";
const EXCERPT: &str = "Alder Works company information";
const REASON: &str = "Vorrei conoscere l’officina.";
const BODY: [u8; 32] = [41; 32];
const DATE: i64 = 1_700_000_000;

fn input(initial: &Frame, goal: Uuid) -> FollowInput {
    let digest = |text: &str| {
        std::array::from_fn(|i| u8::from_str_radix(&text[2 * i..2 * i + 2], 16).unwrap())
    };
    FollowInput {
        owner: OwnerBinding {
            applicant: Uuid::parse_str(&initial.applicant).unwrap(),
            enrollment: Uuid::parse_str(&initial.enrollment).unwrap(),
            selection: Uuid::parse_str(&initial.selection).unwrap(),
            enrollment_operation: Uuid::parse_str(&initial.enrollment_operation).unwrap(),
            original_control_digest: digest(&initial.original_control_digest),
            settlement_digest: digest(&initial.settlement_digest),
            registry_scope: digest(&initial.registry_scope),
            writing_child: Uuid::parse_str(&initial.writing_child).unwrap(),
        },
        goal,
        request: Uuid::new_v4(),
        reason: REASON.into(),
        observation: ReviewedObservation {
            source_url: URL.into(),
            final_url: URL.into(),
            publisher: "Alder Works".into(),
            observed_at: DATE,
            publisher_date: None,
            excerpt: EXCERPT.into(),
            source_body_digest: BODY,
            source_proof: PROOF.into(),
            opening: None,
            channel: Some(ReviewedChannel {
                destination: "jobs@alder.example".into(),
                scope: "Unsolicited applications".into(),
                instructions: "Send your CV to jobs@alder.example.".into(),
                excerpt: "We welcome unsolicited applications. Send your CV to jobs@alder.example."
                    .into(),
            }),
        },
    }
}

fn confirm(
    rows: &PreparedRows<'_>,
    ready: &ReadyShelf,
    follow: &ConfirmedFollow,
) -> Result<String, PrivateStoreUnavailable> {
    assert_eq!(
        follow::confirm_first(rows, ready, follow)?.outcome,
        FollowOutcome::Saved
    );
    Ok(rows.query_row(
        "SELECT f.reason FROM followed_company_follow_outcomes r
         JOIN followed_company_follows f ON f.id=r.association AND f.goal=r.goal AND f.company=r.company
         JOIN followed_company_observations o ON o.id=r.original_observation AND o.id=f.reviewed_observation
         WHERE r.request=?1 AND r.goal=?2 AND r.intent_digest=?3 AND r.outcome='saved' AND o.excerpt=?4",
        rusqlite::params![follow.request().as_bytes().as_slice(), follow.goal().as_bytes().as_slice(), follow.intent_digest().as_slice(), EXCERPT],
        |row| row.get(0),
    )?)
}

fn frames(log: &[u8], prefix: &[u8]) -> Vec<serde_json::Value> {
    let suffix = log.strip_prefix(prefix).unwrap();
    if suffix.is_empty() {
        return Vec::new();
    }
    let mut suffix = suffix
        .strip_prefix(b"kareero-company-lifecycle-v1\n")
        .unwrap();
    let mut frames = Vec::new();
    while !suffix.is_empty() {
        let length = u32::from_le_bytes(suffix[..4].try_into().unwrap()) as usize;
        let payload = &suffix[36..36 + length];
        assert_eq!(&suffix[4..36], Sha256::digest(payload).as_slice());
        frames.push(serde_json::from_slice(payload).unwrap());
        suffix = &suffix[36 + length..];
    }
    frames
}

fn events(log: Vec<u8>, prefix: &[u8]) -> Vec<String> {
    frames(&log, prefix)
        .into_iter()
        .map(|frame| frame["event"].as_str().unwrap().to_owned())
        .collect()
}

fn goal(location: &Path) -> Uuid {
    let goal = Uuid::new_v4();
    GoalStore::new(location)
        .create_goal(CreateGoalInput {
            id: goal.to_string(),
            title: "Synthetic company writer goal".into(),
            aim: None,
        })
        .unwrap();
    goal
}

fn pair_location(
    config: &Path,
    location: &Path,
    initial: &Frame,
    chain: &[serde_json::Value],
) -> PathBuf {
    let namespace = chain[0]["namespace"].as_str().unwrap();
    reserved_child(config, location)
        .join(format!("applicant-writing-{}", initial.writing_child))
        .join(format!("followed-companies-{namespace}"))
}

#[test]
#[ignore = "needs an isolated account"]
fn explicit_follow_provisions_one_original_and_a_later_owner_read_recovers_it() {
    let (location, config) = isolated_application_paths();
    let receipt = confirm_with_original_writing(&location, &config);
    let initial = start_frame(&config, &location);
    let goal = goal(&location);
    let selected = ApplicantSelection {
        applicant_id: receipt.applicant_id,
        enrollment_generation: receipt.enrollment_generation,
        selection_generation: receipt.selection_generation,
    };
    let before = original_bytes(&config);
    let mut foreign = input(&initial, goal);
    foreign.owner.selection = Uuid::new_v4();
    let foreign = foreign.freeze().unwrap();
    let follow = input(&initial, goal).freeze().unwrap();
    let current = |owner: &ApplicantSelection, id| *owner == selected && id == goal;
    assert!(
        write_company_follow(
            &config,
            &location,
            &foreign,
            &current,
            |_, _, _| panic!("unconfirmed owner reached a domain write"),
            |_, _| Ok(())
        )
        .is_err()
    );
    assert!(
        write_company_follow(
            &config,
            &location,
            &follow,
            &|_, _| false,
            |_, _, _| panic!("unconfirmed owner reached a domain write"),
            |_, _| Ok(())
        )
        .is_err()
    );
    assert_eq!(original_bytes(&config), before);
    let attempts = Cell::new(0);
    let saved = write_company_follow(
        &config,
        &location,
        &follow,
        &current,
        |rows, ready, first| {
            assert!(first);
            attempts.set(attempts.get() + 1);
            follow::save(rows, ready, &follow, first)
        },
        |rows, ready| confirm(rows, ready, &follow),
    )
    .unwrap();
    assert_eq!(saved, REASON);
    assert_eq!(attempts.get(), 1);
    let ready = original_bytes(&config);
    assert_eq!(ready.0, before.0);
    assert_eq!(
        events(ready.1.clone(), &before.1),
        [
            "migration_started",
            "migration_settled",
            "provisioning_started",
            "directory_created",
            "main_created",
            "journal_created",
            "ready",
        ]
    );
    let native = FirstApplicantAuthority::new(config.clone());
    crate::saved_goal_entries::assert_company_shelf_wire(
        &location,
        &native,
        goal,
        json!({"status":"available","companies":[{"name":"Alder Works","officialDomain":"alder.example","qualifier":null}]}),
        false,
    );
    let same = write_company_follow(
        &config,
        &location,
        &follow,
        &current,
        |_, _, _| panic!("an exact committed original reached another mutation"),
        |rows, ready| confirm(rows, ready, &follow),
    )
    .unwrap();
    assert_eq!(same, REASON);
    assert_eq!(original_bytes(&config), ready);

    let directory = pair_location(&config, &location, &initial, &frames(&ready.1, &before.1));
    let blocked = || {
        assert!(
            write_company_follow(
                &config,
                &location,
                &follow,
                &current,
                |_, _, _| panic!("untrusted physical names reached the domain effect"),
                |_, _| -> Result<(), _> { panic!("disputed originals reached a receipt") },
            )
            .is_err()
        );
    };
    let wal = directory.join("followed-companies.sqlite3-wal");
    fs::write(&wal, b"controlled forbidden sidecar").unwrap();
    blocked();
    assert_eq!(fs::read(&wal).unwrap(), b"controlled forbidden sidecar");
    fs::remove_file(wal).unwrap();
    let journal = directory.join("followed-companies.sqlite3-journal");
    let held = directory.join("controlled-original-journal");
    fs::rename(&journal, &held).unwrap();
    fs::copy(&held, &journal).unwrap();
    blocked();
    assert_eq!(fs::read(&journal).unwrap(), fs::read(&held).unwrap());
    assert_eq!(original_bytes(&config), ready);
    fs::remove_file(&journal).unwrap();
    fs::rename(&held, &journal).unwrap();

    let controlled = cfg!(feature = "verified-employer-openings");
    if !controlled {
        // Model the exact same v2 layout the opt-in build creates. The no-proof
        // original receipt and current observation have identical legacy bytes.
        edit_controlled_company_pair(&directory, |rows| {
            let marker: (Vec<u8>, Vec<u8>, Vec<u8>) = rows.query_row(
                "SELECT scope,applicant,enrollment FROM followed_company_store WHERE version=1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )?;
            rows.execute_batch(
                "DROP TABLE followed_company_store;
                 CREATE TABLE followed_company_store (
    slot INTEGER PRIMARY KEY CHECK (slot = 1),
    signature TEXT NOT NULL CHECK (signature = 'kareero-followed-companies'),
    version INTEGER NOT NULL CHECK (version = 2),
    scope BLOB NOT NULL CHECK (length(scope) = 32),
    applicant BLOB NOT NULL CHECK (length(applicant) = 16),
    enrollment BLOB NOT NULL CHECK (length(enrollment) = 16)
) STRICT;
                 CREATE TABLE followed_company_openings (
    observation BLOB PRIMARY KEY CHECK (length(observation) = 16),
    association BLOB NOT NULL CHECK (length(association) = 16),
    company BLOB NOT NULL CHECK (length(company) = 16),
    version INTEGER NOT NULL CHECK (version = 1),
    board_url TEXT NOT NULL CHECK (length(CAST(board_url AS BLOB)) BETWEEN 1 AND 2048),
    title TEXT NOT NULL CHECK (length(CAST(title AS BLOB)) BETWEEN 1 AND 256),
    FOREIGN KEY (observation, association, company) REFERENCES followed_company_observations (id, association, company)
) STRICT",
            )?;
            rows.execute(
                "INSERT INTO followed_company_store VALUES (1,'kareero-followed-companies',2,?1,?2,?3)",
                rusqlite::params![marker.0, marker.1, marker.2],
            )?;
            Ok(())
        });
    }
    let database = directory.join("followed-companies.sqlite3");
    let shelf_bytes = || (fs::read(&database).unwrap(), fs::read(&journal).unwrap());
    let before_read = shelf_bytes();
    let replayed = write_company_follow(
        &config,
        &location,
        &follow,
        &current,
        |_, _, _| panic!("the v2 Follow probe reached a mutation"),
        |rows, ready| confirm(rows, ready, &follow),
    );
    assert_eq!(replayed.is_ok(), controlled);
    assert_eq!(shelf_bytes(), before_read);
    assert_eq!(original_bytes(&config), ready);
    println!(
        "\nKAREERO_COMPANY_WRITE_CHECK explicit_follow_provisions_one_original_and_a_later_owner_read_recovers_it"
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn rolled_back_first_follow_leaves_an_unconfirmed_original_and_never_replays() {
    let (location, config) = isolated_application_paths();
    confirm_with_original_writing(&location, &config);
    let initial = start_frame(&config, &location);
    let goal = goal(&location);
    let follow = input(&initial, goal).freeze().unwrap();
    let before = original_bytes(&config);
    let ran = Cell::new(false);
    let result = write_company_follow(
        &config,
        &location,
        &follow,
        &|_, g| g == goal,
        |rows, ready, first| {
            assert!(first);
            follow::save(rows, ready, &follow, first)?;
            ran.set(true);
            Err(PrivateStoreUnavailable)
        },
        |_, _| -> Result<(), _> { panic!("rolled-back domain effect reached confirmation") },
    );
    assert!(ran.get());
    assert!(result.is_err());
    let interrupted = original_bytes(&config);
    assert_eq!(
        events(interrupted.1.clone(), &before.1),
        [
            "migration_started",
            "migration_settled",
            "provisioning_started",
            "directory_created",
            "main_created",
            "journal_created",
        ]
    );
    let directory = pair_location(
        &config,
        &location,
        &initial,
        &frames(&interrupted.1, &before.1),
    );
    let main = directory.join("followed-companies.sqlite3");
    let journal = directory.join("followed-companies.sqlite3-journal");
    let originals = (fs::read(&main).unwrap(), fs::read(&journal).unwrap());
    let database =
        rusqlite::Connection::open_with_flags(&main, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .unwrap();
    let schemas: u32 = database
        .query_row("SELECT count(*) FROM sqlite_schema", [], |row| row.get(0))
        .unwrap();
    assert_eq!(schemas, 0);
    database.close().unwrap();
    let native = FirstApplicantAuthority::new(config.clone());
    crate::saved_goal_entries::assert_company_shelf_wire(
        &location,
        &native,
        goal,
        json!({"status":"set_up_again","newEntry":true}),
        false,
    );
    assert!(
        write_company_follow(
            &config,
            &location,
            &follow,
            &|_, _| true,
            |_, _, _| panic!("interrupted provisioning reached another write"),
            |_, _| Ok(())
        )
        .is_err()
    );
    assert_eq!(original_bytes(&config), interrupted);
    assert_eq!(
        (fs::read(&main).unwrap(), fs::read(&journal).unwrap()),
        originals
    );
    println!(
        "\nKAREERO_COMPANY_WRITE_CHECK rolled_back_first_follow_leaves_an_unconfirmed_original_and_never_replays"
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn settled_unused_company_namespace_recovers_one_exact_follow_after_reply_loss() {
    let (location, config) = isolated_application_paths();
    confirm_with_original_writing(&location, &config);
    let initial = start_frame(&config, &location);
    let goal = goal(&location);
    let attempt = input(&initial, goal);
    let request = attempt.request;
    let follow = attempt.freeze().unwrap();
    let (publication, prefix) = original_bytes(&config);
    projection::matched_never_used(&config, &location, &initial, &prefix);
    let settled = original_bytes(&config);
    let current = |owner: &ApplicantSelection, id| {
        owner.applicant_id == follow.owner().applicant
            && owner.enrollment_generation == follow.owner().enrollment
            && owner.selection_generation == follow.owner().selection
            && id == goal
    };
    let expected_openings = Cell::new(0);
    let lost = write_company_follow(
        &config,
        &location,
        &follow,
        &current,
        |rows, ready, first| {
            assert!(first);
            follow::save(rows, ready, &follow, first)
        },
        |rows, ready| {
            let opened = expected_openings.get() + 1;
            expected_openings.set(opened);
            let reason = confirm(rows, ready, &follow)?;
            let stage = frames(&original_bytes(&config).1, &prefix).len();
            if stage == 7 {
                Err(PrivateStoreUnavailable)
            } else {
                assert_eq!(stage, 6);
                Ok(reason)
            }
        },
    );
    assert!(lost.is_err());
    assert_eq!(expected_openings.get(), 3);
    let ready = original_bytes(&config);
    assert_eq!(ready.0, publication);
    assert!(ready.1.starts_with(&settled.1));
    let chain = frames(&ready.1, &prefix);
    assert_eq!(chain.len(), 7);
    let namespace = Uuid::parse_str(chain[0]["namespace"].as_str().unwrap()).unwrap();
    let migration = Uuid::parse_str(chain[0]["migration_operation"].as_str().unwrap()).unwrap();
    let provision = Uuid::parse_str(chain[2]["provisioning_operation"].as_str().unwrap()).unwrap();
    assert_eq!(namespace.simple().to_string(), initial.namespace);
    assert_eq!(migration.simple().to_string(), initial.migration_operation);
    assert_eq!(chain[2]["migration_intent"], hex(&[42; 32]));
    assert_eq!(
        chain[2]["provisioning_intent"],
        hex(&follow
            .provisioning_digest(namespace, migration, [42; 32], provision)
            .unwrap())
    );
    let reason = write_company_follow(
        &config,
        &location,
        &follow,
        &current,
        |_, _, _| panic!("the previously committed request reached a second effect"),
        |rows, ready| confirm(rows, ready, &follow),
    )
    .unwrap();
    assert_eq!(reason, REASON);
    let mut collision = input(&initial, goal);
    collision.request = request;
    collision.reason = "Una ragione diversa.".into();
    let collision = collision.freeze().unwrap();
    assert!(
        write_company_follow(
            &config,
            &location,
            &collision,
            &current,
            |_, _, _| panic!("a different intent entered the writer with an earlier request"),
            |_, _| Ok(()),
        )
        .is_err()
    );
    assert_eq!(original_bytes(&config), ready);
    println!(
        "\nKAREERO_COMPANY_WRITE_CHECK settled_unused_company_namespace_recovers_one_exact_follow_after_reply_loss"
    );
}

fn withdraw_at_frame(expected: usize) {
    let (location, config) = isolated_application_paths();
    confirm_with_original_writing(&location, &config);
    let initial = start_frame(&config, &location);
    let goal = goal(&location);
    let follow = input(&initial, goal).freeze().unwrap();
    let before = original_bytes(&config);
    let cut = Cell::new(false);
    let current = |owner: &ApplicantSelection, id| {
        assert_eq!(owner.applicant_id, follow.owner().applicant);
        assert_eq!(id, goal);
        let stage = frames(&original_bytes(&config).1, &before.1).len();
        if stage == expected {
            cut.set(true);
        }
        !cut.get()
    };
    assert!(
        write_company_follow(
            &config,
            &location,
            &follow,
            &current,
            |_, _, _| panic!("withdrawn owner reached the company transaction"),
            |_, _| -> Result<(), _> { panic!("withdrawn owner reached company confirmation") },
        )
        .is_err()
    );
    assert!(cut.get());
    let interrupted = original_bytes(&config);
    assert_eq!(before.0, interrupted.0);
    let chain = frames(&interrupted.1, &before.1);
    assert_eq!(chain.len(), expected);
    let path = pair_location(&config, &location, &initial, &chain);
    assert_eq!(path.is_dir(), expected >= 4);
    assert_eq!(
        path.join("followed-companies.sqlite3").is_file(),
        expected >= 5
    );
    assert!(!path.join("followed-companies.sqlite3-journal").exists());
    let registry = reserved_child(&config, &location).join("applicant-registry.sqlite3");
    let connection =
        rusqlite::Connection::open_with_flags(registry, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .unwrap();
    if expected == 1 {
        let count: u32 = connection
            .query_row(
                "SELECT count(*) FROM sqlite_schema WHERE name='applicant_followed_companies'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(count, 0);
    } else {
        let (phase, objects): (String, bool) = connection.query_row(
            "SELECT phase,(directory IS NULL AND main IS NULL AND journal IS NULL AND store_scope IS NULL) FROM applicant_followed_companies",
            [], |row| Ok((row.get(0)?, row.get(1)?)),
        ).unwrap();
        assert!(objects);
        assert_eq!(
            phase,
            if expected >= 4 {
                "provisioning"
            } else {
                "never_used"
            }
        );
    }
    connection.close().unwrap();
    // A list which was never used reads as empty. Every other stop offers a set
    // up, which after the first entry still adds no new kind of entry.
    let attested = match expected {
        1 => json!({"status":"set_up_again","newEntry":false}),
        2 => json!({"status":"empty"}),
        _ => json!({"status":"set_up_again","newEntry":true}),
    };
    let native = FirstApplicantAuthority::new(config.clone());
    crate::saved_goal_entries::assert_company_shelf_wire(&location, &native, goal, attested, false);
    assert!(
        write_company_follow(
            &config,
            &location,
            &follow,
            &|_, _| true,
            |_, _, _| panic!("withdrawn intent reached the store on a subsequent call"),
            |_, _| Ok(()),
        )
        .is_err()
    );
    assert_eq!(original_bytes(&config), interrupted);
}

macro_rules! withdrawal_after_frame {
    ($name:ident, $frame:literal) => {
        #[test]
        #[ignore = "needs an isolated account"]
        fn $name() {
            withdraw_at_frame($frame);
            println!(concat!("\nKAREERO_COMPANY_WRITE_CHECK ", stringify!($name)));
        }
    };
}

withdrawal_after_frame!(withdraw_after_company_migration_start, 1);
withdrawal_after_frame!(withdraw_after_company_migration_settlement, 2);
withdrawal_after_frame!(withdraw_after_company_provisioning_start, 3);
withdrawal_after_frame!(withdraw_after_company_directory_creation, 4);
withdrawal_after_frame!(withdraw_after_company_main_creation, 5);

fn submit_follow(
    config: &Path,
    location: &Path,
    follow: &ConfirmedFollow,
) -> Result<FollowReceipt, crate::applicant_enrollment_bootstrap::linux::Unconfirmed> {
    write_company_follow(
        config,
        location,
        follow,
        &|selection, goal| {
            selection.applicant_id == follow.owner().applicant
                && selection.enrollment_generation == follow.owner().enrollment
                && selection.selection_generation == follow.owner().selection
                && goal == follow.goal()
        },
        |rows, ready, fresh| follow::save(rows, ready, follow, fresh),
        |rows, ready| follow::confirm(rows, ready, follow),
    )
}

#[test]
#[ignore = "needs an isolated account"]
fn competing_follow_reviews_preserve_one_original_and_its_private_reason() {
    let (location, config) = isolated_application_paths();
    let location = location.as_path();
    let config = config.as_path();
    let receipt = confirm_with_original_writing(location, config);
    let initial = start_frame(config, location);
    let before = original_bytes(config);
    let goal = goal(location);
    let winner = input(&initial, goal).freeze().unwrap();
    let mut competing = input(&initial, goal);
    competing.reason = "Una ragione diversa.".into();
    competing.observation.excerpt = "New edited official page text.".into();
    competing.observation.observed_at = DATE + 60;
    competing.observation.source_body_digest = [0x62; 32];
    let competing = competing.freeze().unwrap();
    assert_ne!(winner.request(), competing.request());
    let current = |selection: &ApplicantSelection, id| {
        selection.applicant_id == receipt.applicant_id
            && selection.enrollment_generation == receipt.enrollment_generation
            && selection.selection_generation == receipt.selection_generation
            && id == goal
    };

    let saved = std::thread::scope(|scope| {
        use std::{sync::mpsc::sync_channel, time::Duration};

        let timeout = Duration::from_secs(10);
        let (start, wait) = sync_channel(1);
        let (result, observed) = sync_channel(1);
        let competing = &competing;
        let current = &current;
        scope.spawn(move || {
            if wait.recv_timeout(timeout).is_err() {
                return;
            }
            let effect = Cell::new(false);
            let confirmation = Cell::new(false);
            let attempt = write_company_follow(
                config,
                location,
                competing,
                current,
                |rows, ready, fresh| {
                    effect.set(true);
                    follow::save(rows, ready, competing, fresh)
                },
                |rows, ready| {
                    confirmation.set(true);
                    follow::confirm(rows, ready, competing)
                },
            );
            let _ = result.send((attempt.is_err(), effect.get(), confirmation.get()));
        });

        // The account writer has exclusive custody before either request can
        // initialize the shelf. Account admission uses a nonblocking lock.
        with_original_company_writer(config, location, |writer| {
            start.send(()).unwrap();
            assert_eq!(
                observed.recv_timeout(timeout).unwrap(),
                (true, false, false)
            );
            assert_eq!(original_bytes(config), before);
            writer.write_company_follow(
                &winner,
                current,
                |rows, ready, fresh| {
                    assert!(fresh);
                    follow::save(rows, ready, &winner, fresh)
                },
                |rows, ready, fresh| {
                    assert!(fresh);
                    follow::confirm_first(rows, ready, &winner)
                },
            )
        })
    })
    .unwrap();
    assert_eq!(saved.request, winner.request());
    assert_eq!(saved.goal, goal);
    assert_eq!(saved.outcome, FollowOutcome::Saved);
    let ready = original_bytes(config);
    let pair = pair_location(config, location, &initial, &frames(&ready.1, &before.1));
    let verify_original = |outcomes| {
        let connection = rusqlite::Connection::open_with_flags(
            pair.join("followed-companies.sqlite3"),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .unwrap();
        let material: (String, String, i64, Vec<u8>) = connection
            .query_row(
                "SELECT f.reason, o.excerpt, o.observed_at, o.source_body_digest
                 FROM followed_company_follows f JOIN followed_company_observations o
                   ON (o.id,o.association,o.company)=(f.reviewed_observation,f.id,f.company)
                 WHERE (f.id,f.goal,f.company,f.current_observation)=(?1,?2,?3,?4)",
                rusqlite::params![
                    saved.association.as_bytes().as_slice(),
                    goal.as_bytes().as_slice(),
                    saved.company.as_bytes().as_slice(),
                    saved.observation.as_bytes().as_slice()
                ],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .unwrap();
        assert_eq!(
            material,
            (REASON.into(), EXCERPT.into(), DATE, BODY.to_vec())
        );
        let counts: (u32, u32, u32, u32) = connection
            .query_row(
                "SELECT (SELECT count(*) FROM followed_company_identities),
                        (SELECT count(*) FROM followed_company_follows),
                        (SELECT count(*) FROM followed_company_observations),
                        (SELECT count(*) FROM followed_company_follow_outcomes)",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .unwrap();
        assert_eq!(counts, (1, 1, 1, outcomes));
        connection.close().unwrap();
    };
    verify_original(1);
    let acknowledged = submit_follow(config, location, &competing).unwrap();
    assert!(
        acknowledged
            == FollowReceipt {
                request: competing.request(),
                outcome: FollowOutcome::AlreadyFollowed,
                ..saved
            }
    );
    for (follow, expected) in [(&winner, saved), (&competing, acknowledged)] {
        let replay = write_company_follow(
            config,
            location,
            follow,
            &current,
            |_, _, _| panic!("an exact committed request reached another mutation"),
            |rows, ready| follow::confirm(rows, ready, follow),
        );
        assert!(replay.unwrap() == expected);
    }
    let mut conflicting = input(&initial, goal);
    conflicting.request = winner.request();
    conflicting.reason = "A changed private reason.".into();
    let conflicting = conflicting.freeze().unwrap();
    assert!(
        write_company_follow(
            config,
            location,
            &conflicting,
            &current,
            |_, _, _| panic!("a conflicting request reached another mutation"),
            |rows, ready| follow::confirm(rows, ready, &conflicting),
        )
        .is_err()
    );
    verify_original(2);
    assert_eq!(original_bytes(config), ready);
    println!(
        "\nKAREERO_COMPANY_WRITE_CHECK competing_follow_reviews_preserve_one_original_and_its_private_reason"
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn actual_follow_reuses_only_exact_identity_and_keeps_each_original_receipt() {
    let (location, config) = isolated_application_paths();
    confirm_with_original_writing(&location, &config);
    let initial = start_frame(&config, &location);
    let prefix = original_bytes(&config).1;
    let first_goal = goal(&location);
    let second_goal = goal(&location);
    let mut original = input(&initial, first_goal);
    original.reason = format!("  {REASON}\n");
    let original_request = original.request;
    let original = original.freeze().unwrap();
    let saved = submit_follow(&config, &location, &original).unwrap();
    assert_eq!(saved.outcome, FollowOutcome::Saved);
    assert_eq!(saved.request, original_request);
    assert_eq!(saved.goal, first_goal);

    let mut other_review = input(&initial, first_goal);
    other_review.reason = "Una ragione diversa.".into();
    other_review.observation.excerpt = "New edited official page text.".into();
    other_review.observation.observed_at = DATE + 60;
    other_review.observation.source_body_digest = [0x62; 32];
    let duplicate = other_review.freeze().unwrap();
    let acknowledged = submit_follow(&config, &location, &duplicate).unwrap();
    assert!(
        acknowledged
            == FollowReceipt {
                request: duplicate.request(),
                outcome: FollowOutcome::AlreadyFollowed,
                ..saved
            }
    );
    assert!(submit_follow(&config, &location, &original).unwrap() == saved);
    assert!(submit_follow(&config, &location, &duplicate).unwrap() == acknowledged);

    let mut second = input(&initial, second_goal);
    second.reason = "Il motivo per l’altro obiettivo.".into();
    let second = second.freeze().unwrap();
    let independently_saved = submit_follow(&config, &location, &second).unwrap();
    assert_eq!(independently_saved.outcome, FollowOutcome::Saved);
    assert_eq!(independently_saved.company, saved.company);
    assert_ne!(independently_saved.association, saved.association);
    assert_ne!(independently_saved.observation, saved.observation);

    let mut disputed = input(&initial, first_goal);
    disputed.observation.source_proof =
        PROOF.replace("official company information", "other claimed company");
    assert!(submit_follow(&config, &location, &disputed.freeze().unwrap()).is_err());
    let mut collision = input(&initial, second_goal);
    collision.request = original_request;
    assert!(submit_follow(&config, &location, &collision.freeze().unwrap()).is_err());

    let mut namesake = input(&initial, first_goal);
    namesake.observation.source_proof = PROOF.replace("alder.example", "other-alder.example");
    namesake.observation.source_url = URL.replace("alder.example", "other-alder.example");
    namesake.observation.final_url = namesake.observation.source_url.clone();
    namesake.observation.channel = None;
    let distinct = submit_follow(&config, &location, &namesake.freeze().unwrap()).unwrap();
    assert_eq!(distinct.outcome, FollowOutcome::Saved);
    assert_ne!(distinct.company, saved.company);

    let pair = pair_location(
        &config,
        &location,
        &initial,
        &frames(&original_bytes(&config).1, &prefix),
    );
    let connection = rusqlite::Connection::open_with_flags(
        pair.join("followed-companies.sqlite3"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    let original_material: (String, String, i64, String, String) = connection.query_row(
        "SELECT f.reason, o.excerpt, o.observed_at, o.channel_destination, o.channel_scope
         FROM followed_company_follows f JOIN followed_company_observations o ON o.id=f.reviewed_observation
         WHERE f.id=?1",
        [saved.association.as_bytes().as_slice()],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
    ).unwrap();
    assert_eq!(
        original_material,
        (
            format!("  {REASON}\n"),
            EXCERPT.into(),
            DATE,
            "jobs@alder.example".into(),
            "Unsolicited applications".into()
        )
    );
    let totals: (u32, u32, u32, u32) = connection
        .query_row(
            "SELECT (SELECT count(*) FROM followed_company_identities),
                (SELECT count(*) FROM followed_company_follows),
                (SELECT count(*) FROM followed_company_observations),
                (SELECT count(*) FROM followed_company_follow_outcomes)",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .unwrap();
    assert_eq!(totals, (2, 3, 3, 4));
    connection.close().unwrap();
    let real_current = record_controlled_later_observation(&pair, saved, "alder.example");
    let inspect = |rows: &PreparedRows<'_>, ready: &ReadyShelf| {
        let first = follow::cold(rows, ready, first_goal, original_request)?;
        assert!(first.receipt() == &saved);
        assert!(first.is_first_save());
        assert_eq!(first.intent_digest(), original.intent_digest());
        let recorded_duplicate = follow::cold(rows, ready, first_goal, duplicate.request())?;
        assert!(recorded_duplicate.receipt() == &acknowledged);
        assert!(!recorded_duplicate.is_first_save());
        assert_eq!(
            recorded_duplicate.intent_digest(),
            duplicate.intent_digest()
        );
        assert!(follow::cold(rows, ready, first_goal, independently_saved.request).is_err());
        let page = follow::cold_current_goal(rows, ready, first_goal, None)?;
        assert_eq!(page.len(), 3);
        assert!(page.contains(&first));
        assert!(page.contains(&recorded_duplicate));
        assert!(
            page.windows(2)
                .all(|pair| pair[0].receipt().request < pair[1].receipt().request)
        );
        assert_eq!(
            follow::cold_current_goal(rows, ready, first_goal, page.first())?
                .iter()
                .map(|witness| witness.receipt().request)
                .collect::<Vec<_>>(),
            page[1..]
                .iter()
                .map(|witness| witness.receipt().request)
                .collect::<Vec<_>>(),
        );
        assert!(follow::cold_current_goal(rows, ready, second_goal, page.first()).is_err());

        let companies = follow::saved_companies(rows, ready, first_goal)?;
        assert_eq!(companies.len(), 2);
        assert!(
            companies
                .iter()
                .all(|company| company.label().name == "Alder Works")
        );
        assert_eq!(companies[0].label().official_domain, "alder.example");
        assert_eq!(companies[1].label().official_domain, "other-alder.example");
        assert!(*companies[0].original_receipt() == first);
        assert!(companies[1].original_receipt().receipt() == &distinct);
        let selected = &companies[0];
        let details = follow::read_company(rows, ready, first_goal, selected)?;
        assert_eq!(details.reason, format!("  {REASON}\n"));
        assert_eq!(details.original.excerpt, EXCERPT);
        assert_eq!(
            details.original.channel.as_ref().unwrap().destination,
            "jobs@alder.example"
        );
        assert_eq!(
            details.current.excerpt,
            "A later official observation for Alder Works."
        );
        assert!(details.current.channel.is_none());
        assert_eq!(details.check_status, follow::CompanyCheckStatus::Changed);
        assert_eq!(details.history.len(), 1);
        assert_eq!(details.history[0].id(), saved.observation);
        assert_eq!(details.history[0].observation().excerpt, EXCERPT);
        assert!(
            follow::read_company_history(
                rows,
                ready,
                first_goal,
                selected,
                details.history.first()
            )?
            .is_empty()
        );
        assert!(follow::read_company(rows, ready, second_goal, selected).is_err());
        let namesake = follow::read_company(rows, ready, first_goal, &companies[1])?;
        assert!(namesake.original.channel.is_none());
        assert!(namesake.history.is_empty());
        assert!(
            follow::read_company_history(
                rows,
                ready,
                first_goal,
                &companies[1],
                details.history.first()
            )
            .is_err()
        );
        follow::confirm_first(rows, ready, &original)
    };
    let recover = || {
        write_company_follow(
            &config,
            &location,
            &original,
            &|selection, goal| {
                selection.applicant_id == original.owner().applicant && goal == first_goal
            },
            |_, _, _| panic!("cold receipt read reached a mutation"),
            inspect,
        )
    };
    assert!(recover().unwrap() == saved);
    let read_second = write_company_follow(
        &config,
        &location,
        &second,
        &|selection, goal| {
            selection.applicant_id == second.owner().applicant && goal == second_goal
        },
        |_, _, _| panic!("the second goal detail reached a mutation"),
        |rows, ready| {
            let companies = follow::saved_companies(rows, ready, second_goal)?;
            assert_eq!(companies.len(), 1);
            let company = &companies[0];
            assert!(company.original_receipt().receipt() == &independently_saved);
            assert!(!company.original_receipt().is_first_save());
            let details = follow::read_company(rows, ready, second_goal, company)?;
            assert_eq!(details.reason, "Il motivo per l’altro obiettivo.");
            assert_eq!(details.original.excerpt, EXCERPT);
            assert_eq!(details.current.excerpt, EXCERPT);
            assert_eq!(details.check_status, follow::CompanyCheckStatus::Confirmed);
            assert!(details.history.is_empty());
            Ok(())
        },
    );
    assert!(read_second.is_ok());

    // A namesake has its own internally consistent page and evidence digest.
    // Even when all the association IDs agree, never show that publisher's
    // instructions for the original company, as current or earlier evidence.
    let forged = record_controlled_later_observation(&pair, saved, "other-alder.example");
    for as_history in [false, true] {
        if as_history {
            edit_controlled_company_pair(&pair, |rows| {
                assert_eq!(
                    rows.execute(
                        "UPDATE followed_company_follows SET current_observation=?1 WHERE id=?2",
                        rusqlite::params![
                            real_current.as_bytes().as_slice(),
                            saved.association.as_bytes().as_slice()
                        ]
                    )?,
                    1
                );
                Ok(())
            });
        }
        let checked = Cell::new(false);
        let held = write_company_follow(
            &config,
            &location,
            &original,
            &|_, _| true,
            |_, _, _| panic!("opening a company must not write"),
            |rows, ready| {
                let companies = follow::saved_companies(rows, ready, first_goal)?;
                let saved = &companies[0];
                assert!(follow::read_company(rows, ready, first_goal, saved).is_err());
                if as_history {
                    assert!(
                        follow::read_company_history(rows, ready, first_goal, saved, None).is_err()
                    );
                }
                checked.set(true);
                follow::confirm_first(rows, ready, &original)
            },
        );
        assert!(held.is_ok() && checked.get());
    }
    edit_controlled_company_pair(&pair, |rows| {
        assert_eq!(
            rows.execute(
                "DELETE FROM followed_company_observations WHERE id=?1",
                [forged.as_bytes().as_slice()]
            )?,
            1
        );
        Ok(())
    });
    assert!(recover().unwrap() == saved);

    // A second confirmation may have exactly the first reason and source.
    // The independently recorded first operation still decides which won.
    let mut same = input(&initial, first_goal);
    same.reason = original.reason().to_owned();
    let same = same.freeze().unwrap();
    let same_result = submit_follow(&config, &location, &same).unwrap();
    assert_eq!(same_result.outcome, FollowOutcome::AlreadyFollowed);
    let exchange_winner = |demote: Uuid, promote: Uuid| {
        edit_controlled_company_pair(&pair, |rows| {
            assert_eq!(rows.execute("UPDATE followed_company_follow_outcomes SET outcome='already_followed' WHERE request=?1 AND outcome='saved'",[demote.as_bytes().as_slice()])?,1);
            assert_eq!(rows.execute("UPDATE followed_company_follow_outcomes SET outcome='saved' WHERE request=?1 AND outcome='already_followed'",[promote.as_bytes().as_slice()])?,1);
            Ok(())
        })
    };
    exchange_winner(original_request, same.request());
    let inspected = Cell::new(false);
    let recovery = write_company_follow(
        &config,
        &location,
        &original,
        &|_, _| true,
        |_, _, _| panic!("receipt inspection cannot save again"),
        |rows, ready| {
            inspected.set(true);
            assert!(follow::cold(rows, ready, first_goal, original_request).is_err());
            assert!(follow::cold(rows, ready, first_goal, same.request()).is_err());
            assert!(follow::confirm(rows, ready, &same).is_err());
            assert!(follow::cold_current_goal(rows, ready, first_goal, None).is_err());
            assert!(follow::saved_companies(rows, ready, first_goal).is_err());
            follow::confirm(rows, ready, &original)
        },
    );
    assert!(recovery.is_err() && inspected.get());
    exchange_winner(same.request(), original_request);
    assert!(submit_follow(&config, &location, &original).unwrap() == saved);
    assert!(submit_follow(&config, &location, &same).unwrap() == same_result);

    edit_controlled_company_pair(&pair, |rows| {
        rows.execute(
            "UPDATE followed_company_follows SET reason='Altered private reason' WHERE id=?1",
            [saved.association.as_bytes().as_slice()],
        )?;
        Ok(())
    });
    let missing = write_company_follow(
        &config,
        &location,
        &original,
        &|_, _| true,
        |_, _, _| panic!("an altered winning reason reached a mutation"),
        |rows, ready| {
            assert!(follow::cold(rows, ready, first_goal, original_request).is_err());
            follow::confirm(rows, ready, &original)
        },
    );
    assert!(missing.is_err());
    edit_controlled_company_pair(&pair, |rows| {
        rows.execute(
            "UPDATE followed_company_follows SET reason=?1 WHERE id=?2",
            rusqlite::params![
                format!("  {REASON}\n"),
                saved.association.as_bytes().as_slice()
            ],
        )?;
        rows.execute(
            "DELETE FROM followed_company_follow_outcomes WHERE request=?1",
            [original_request.as_bytes().as_slice()],
        )?;
        Ok(())
    });
    assert!(
        write_company_follow(
            &config,
            &location,
            &duplicate,
            &|_, _| true,
            |_, _, _| panic!("a duplicate without its original reached another mutation"),
            |rows, ready| {
                assert!(follow::cold(rows, ready, first_goal, duplicate.request()).is_err());
                follow::confirm(rows, ready, &duplicate)
            },
        )
        .is_err()
    );
    // A Ready shelf can be empty, but an independently settled first
    // request cannot rebuild its own missing winning association.
    edit_controlled_company_pair(&pair, |rows| {
        rows.execute("DELETE FROM followed_company_follow_outcomes", [])?;
        rows.execute("DELETE FROM followed_company_observations", [])?;
        rows.execute("DELETE FROM followed_company_follows", [])?;
        rows.execute("DELETE FROM followed_company_identities", [])?;
        Ok(())
    });
    let missing_winner = Cell::new(false);
    let tried = write_company_follow(
        &config,
        &location,
        &original,
        &|_, _| true,
        |rows, ready, fresh| {
            assert!(!fresh);
            assert!(follow::saved_companies(rows, ready, first_goal)?.is_empty());
            missing_winner.set(true);
            let refused = follow::save(rows, ready, &original, false);
            assert!(refused.is_err());
            assert!(follow::saved_companies(rows, ready, first_goal)?.is_empty());
            refused
        },
        |_, _| Ok(()),
    );
    assert!(tried.is_err() && missing_winner.get());
    println!(
        "\nKAREERO_COMPANY_WRITE_CHECK actual_follow_reuses_only_exact_identity_and_keeps_each_original_receipt"
    );
}

fn edit_controlled_company_pair(
    pair: &Path,
    edit: impl FnOnce(&rusqlite::Transaction<'_>) -> rusqlite::Result<()>,
) {
    let main = pair.join("followed-companies.sqlite3");
    let journal = pair.join("followed-companies.sqlite3-journal");
    let identity = || {
        [&main, &journal]
            .map(|path| ObjectWitness::original(&File::open(path).unwrap(), false).unwrap())
    };
    let prior = identity();
    let mut db =
        rusqlite::Connection::open_with_flags(&main, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)
            .unwrap();
    let mode: String = db
        .query_row("PRAGMA journal_mode=PERSIST", [], |row| row.get(0))
        .unwrap();
    assert_eq!(mode, "persist");
    let rows = db.transaction().unwrap();
    edit(&rows).unwrap();
    rows.commit().unwrap();
    db.close().unwrap();
    assert!(identity() == prior);
}

fn record_controlled_later_observation(pair: &Path, original: FollowReceipt, domain: &str) -> Uuid {
    let observation = Uuid::new_v4();
    let url = URL.replace("alder.example", domain);
    let proof = PROOF.replace("alder.example", domain);
    let final_url = format!("{url}/current");
    let excerpt = "A later official observation for Alder Works.";
    let body = [0x73; 32];
    let time = DATE + 600;
    let canonical = serde_json::to_vec(&(
        observation.simple().to_string(),
        original.association.simple().to_string(),
        original.company.simple().to_string(),
        &url,
        &final_url,
        "Alder Works",
        time,
        Some("2023-11-14"),
        excerpt,
        hex(&body),
        &proof,
        None::<String>,
        None::<String>,
        None::<String>,
        None::<String>,
    ))
    .unwrap();
    let mut digest = Sha256::new();
    digest.update(b"kareero-company-observation-v1\0");
    digest.update(canonical);
    let evidence: [u8; 32] = digest.finalize().into();
    edit_controlled_company_pair(pair, |rows| {
        assert_eq!(rows.execute(
            "INSERT INTO followed_company_observations VALUES (?1,?2,?3,?4,?5,'Alder Works',?6,'2023-11-14',?7,?8,?9,NULL,NULL,NULL,NULL,?10)",
            rusqlite::params![observation.as_bytes().as_slice(), original.association.as_bytes().as_slice(),
                original.company.as_bytes().as_slice(), &url, &final_url, time, excerpt, body.as_slice(), &proof, evidence.as_slice()],
        )?, 1);
        assert_eq!(rows.execute(
            "UPDATE followed_company_follows SET current_observation=?1,check_status='changed' WHERE id=?2",
            rusqlite::params![observation.as_bytes().as_slice(), original.association.as_bytes().as_slice()],
        )?, 1);
        Ok(())
    });
    observation
}

#[test]
#[ignore = "needs an isolated account"]
fn followed_companies_are_read_and_saved_after_the_disk_is_renumbered() {
    isolated_application_paths();
    // The new numbers reach every thread, so the journey has its own process.
    let (_, module) = module_path!().split_once("::").unwrap();
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            &format!("{module}::{}", source_check::renumbered::CHILD),
            "--ignored",
            "--show-output",
            "--test-threads=1",
        ])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success()
            && stdout
                .lines()
                .filter(|line| *line == source_check::renumbered::COMPLETE)
                .count()
                == 1,
        "the renumbered company journey failed"
    );
    println!(
        "\nKAREERO_COMPANY_WRITE_CHECK followed_companies_are_read_and_saved_after_the_disk_is_renumbered"
    );
}

mod source_check;

const STOPPED_DATABASE: &str = "KAREERO_STOPPED_SAVE_DATABASE";
const STOPPED_STATEMENT: &str = "KAREERO_STOPPED_SAVE_STATEMENT";
// Spills the page cache, so SQLite syncs its journal and changes the database.
const SYNCED_CHANGE: &str = "PRAGMA cache_size=1; BEGIN;
    CREATE TABLE stopped_save(x BLOB);
    WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<64)
    INSERT INTO stopped_save SELECT randomblob(4096) FROM n;";
// Stays in the page cache, so the journal is never synced.
const UNSYNCED_CHANGE: &str = "BEGIN; CREATE TABLE stopped_save(x BLOB);";

fn journal_of(database: &Path) -> PathBuf {
    let mut name = database.as_os_str().to_owned();
    name.push("-journal");
    name.into()
}

fn journal_active(database: &Path) -> bool {
    let bytes = fs::read(journal_of(database)).unwrap();
    bytes.iter().take(28).any(|byte| *byte != 0)
}

/// Kill a second process inside a transaction on the original database.
fn stop_a_save(test: &str, database: &Path, statement: &str) {
    use std::os::unix::process::ExitStatusExt;
    let selector = module_path!().split_once("::").unwrap().1;
    let status = Command::new(std::env::current_exe().unwrap())
        .args([
            &format!("{selector}::{test}"),
            "--exact",
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(STOPPED_DATABASE, database)
        .env(STOPPED_STATEMENT, statement)
        // The hosted check reads one test's report; the child's must not join it.
        .stdout(std::process::Stdio::null())
        .status()
        .unwrap();
    assert_eq!(status.signal(), Some(libc::SIGKILL));
    assert!(journal_active(database));
}

fn stop_here_when_asked() {
    let Some(database) = std::env::var_os(STOPPED_DATABASE) else {
        return;
    };
    if let Some(signal) = std::env::var_os(FIRST_SAVE_SIGNAL) {
        stop_a_first_save_here(Path::new(&database), Path::new(&signal));
    }
    let connection = rusqlite::Connection::open(PathBuf::from(database)).unwrap();
    connection
        .execute_batch("PRAGMA journal_mode=PERSIST")
        .unwrap();
    connection
        .execute_batch(&std::env::var(STOPPED_STATEMENT).unwrap())
        .unwrap();
    // SAFETY: the signal ends this disposable child without unwinding.
    unsafe { libc::raise(libc::SIGKILL) };
}

const FIRST_SAVE_SIGNAL: &str = "KAREERO_STOPPED_FIRST_SAVE_SIGNAL";

/// Save for the first time in `database` and wait to be killed between the
/// synced journal and the first page of the database.
fn stop_a_first_save_here(database: &Path, signal: &Path) {
    let leaf = database.file_name().unwrap().to_str().unwrap();
    ordinary_store::pause::arm_stop(leaf, ordinary_store::pause::Stop::JournalSynced, signal);
    let connection = rusqlite::Connection::open(database).unwrap();
    connection
        .execute_batch("PRAGMA journal_mode=PERSIST")
        .unwrap();
    connection
        .execute_batch("CREATE TABLE stopped_save(x BLOB)")
        .unwrap();
    panic!("the first save was not held");
}

fn stop_a_first_save(test: &str, database: &Path) {
    let selector = module_path!().split_once("::").unwrap().1;
    let signal = std::env::temp_dir().join(format!("first-save-{}", Uuid::new_v4()));
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            &format!("{selector}::{test}"),
            "--exact",
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(STOPPED_DATABASE, database)
        .env(FIRST_SAVE_SIGNAL, &signal)
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let held = (0..3000).any(|_| {
        std::thread::sleep(std::time::Duration::from_millis(10));
        signal.exists() || child.try_wait().unwrap().is_some()
    }) && signal.exists();
    child.kill().unwrap();
    child.wait().unwrap();
    assert!(held, "the first save was not held");
    // SQLite wrote and synced a journal of no pages, and no page yet.
    let journal = fs::read(journal_of(database)).unwrap();
    assert!(fs::read(database).unwrap().is_empty());
    assert!(journal[..8] != [0; 8] && journal[16..20] == [0; 4]);
}

/// The bytes of a store and of the journal beside it.
fn pair_bytes(database: &Path) -> (Option<Vec<u8>>, Option<Vec<u8>>) {
    (fs::read(database).ok(), fs::read(journal_of(database)).ok())
}

/// Write the bytes back into the same two files.
fn write_pair_back(database: &Path, bytes: &(Option<Vec<u8>>, Option<Vec<u8>>)) {
    fs::write(database, bytes.0.as_ref().unwrap()).unwrap();
    fs::write(journal_of(database), bytes.1.as_ref().unwrap()).unwrap();
}

#[test]
#[ignore = "needs an isolated account"]
fn a_start_keeps_every_recorded_journal_and_recovers_each_store_by_itself() {
    use crate::applicant_enrollment_bootstrap::linux::anchor::{
        exclusion_store,
        report_store::{self, experience_store},
        restore_stopped_saves, route_checks,
    };
    let (location, config) = isolated_application_paths();
    stop_here_when_asked();
    let test = "a_start_keeps_every_recorded_journal_and_recovers_each_store_by_itself";
    confirm_with_original_writing(&location, &config);
    let initial = start_frame(&config, &location);
    let prefix = original_bytes(&config).1;
    let goal = goal(&location);
    let follow = input(&initial, goal).freeze().unwrap();
    submit_follow(&config, &location, &follow).unwrap();

    let company = Uuid::new_v4();
    let note = experience_store::Change::save(None, "Synthetic private note".into()).unwrap();
    with_protected_writing(&config, &location, WritingAccess::Write, |owner| {
        route_checks::few_in_each_answer(|| {
            experience_store::commit(owner, company, &|| true, &note)
        })?;
        report_store::prepare_first(owner)?;
        exclusion_store::prepare_first_then(owner, &|| true, |_, _| Ok(()))
    })
    .unwrap();

    let chain = frames(&original_bytes(&config).1, &prefix);
    let company_store =
        pair_location(&config, &location, &initial, &chain).join("followed-companies.sqlite3");
    let writing = company_store.parent().unwrap().parent().unwrap().to_owned();
    let reports = writing.join("prior-application-reports.sqlite3");
    let exclusions = writing.join("employer-exclusions.sqlite3");
    let notes = writing.join("private-employer-experiences.sqlite3");

    // A first save which stopped before its first page: SQLite would delete the
    // journal which the store's record names.
    for database in [&reports, &exclusions] {
        stop_a_first_save(test, database);
        let stopped = pair_bytes(database);
        let recovery = restore_stopped_saves(&config, &location);
        assert!(
            pair_bytes(database) == stopped,
            "a recorded journal changed"
        );
        assert!(recovery.reports.is_ok() && recovery.exclusions.is_ok());
    }
    let first_journal = fs::read(journal_of(&reports)).unwrap();

    // A ready list beside the journal of a first save: rolling it back would
    // cut the saved companies to nothing.
    let saved = pair_bytes(&company_store);
    fs::write(journal_of(&company_store), &first_journal).unwrap();
    let stopped = pair_bytes(&company_store);
    let recovery = restore_stopped_saves(&config, &location);
    assert!(pair_bytes(&company_store) == stopped, "the list changed");
    assert!(recovery.followed_companies.is_ok());
    write_pair_back(&company_store, &saved);

    // An emptied database beside an active journal, also in the applicant
    // registry which followed companies write to.
    let registry = writing.parent().unwrap().join("applicant-registry.sqlite3");
    for database in [&registry, &company_store, &notes] {
        let saved = pair_bytes(database);
        stop_a_save(test, database, SYNCED_CHANGE);
        fs::OpenOptions::new()
            .write(true)
            .open(database)
            .unwrap()
            .set_len(0)
            .unwrap();
        let stopped = pair_bytes(database);
        restore_stopped_saves(&config, &location);
        assert!(
            pair_bytes(database) == stopped,
            "a recorded journal changed"
        );
        write_pair_back(database, &saved);
    }

    // A replaced report journal is refused, and the stores beside it are still
    // recovered.
    let journal = journal_of(&reports);
    let held = writing.join("controlled-original-journal");
    fs::rename(&journal, &held).unwrap();
    fs::copy(&held, &journal).unwrap();
    let replaced = pair_bytes(&reports);
    for database in [&company_store, &notes] {
        stop_a_save(test, database, SYNCED_CHANGE);
    }
    let recovery = restore_stopped_saves(&config, &location);
    assert!(recovery.reports.is_err());
    assert!(recovery.follow_records.is_ok() && recovery.followed_companies.is_ok());
    assert!(recovery.exclusions.is_ok() && recovery.experiences.is_ok());
    assert!(!journal_active(&company_store) && !journal_active(&notes));
    assert!(
        pair_bytes(&reports) == replaced,
        "the refused store changed"
    );
    fs::remove_file(&journal).unwrap();
    fs::rename(&held, &journal).unwrap();

    submit_follow(&config, &location, &follow).unwrap();
    println!(
        "\nKAREERO_COMPANY_WRITE_CHECK a_start_keeps_every_recorded_journal_and_recovers_each_store_by_itself"
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn saves_stopped_inside_a_transaction_are_readable_again_at_the_next_start() {
    use crate::applicant_enrollment_bootstrap::linux::anchor::{
        report_store::{self, experience_store},
        restore_stopped_saves, route_checks,
    };
    use crate::applicant_enrollment_commands::{ApplicantProfileState, applicant_profile_state};
    let (location, config) = isolated_application_paths();
    stop_here_when_asked();
    let test = "saves_stopped_inside_a_transaction_are_readable_again_at_the_next_start";
    confirm_with_original_writing(&location, &config);
    let initial = start_frame(&config, &location);
    let prefix = original_bytes(&config).1;
    let log = config
        .join("applicant-enrollment")
        .join("applicant-preparation.log");
    let state = || applicant_profile_state(&config, &location);
    let append = |bytes: &[u8]| {
        std::fs::OpenOptions::new()
            .append(true)
            .open(&log)
            .unwrap()
            .write_all(bytes)
            .unwrap();
    };

    // A first entry written only in part, before and after its discriminator.
    for partial in [
        &b"kareero-company"[..],
        &b"kareero-company-lifecycle-v1\n\x40\0\0\0part"[..],
    ] {
        append(partial);
        assert_eq!(state(), ApplicantProfileState::Unverified);
        restore_stopped_saves(&config, &location);
        assert_eq!(original_bytes(&config).1, prefix);
        assert_eq!(state(), ApplicantProfileState::Confirmed);
    }

    let goal = goal(&location);
    let follow = input(&initial, goal).freeze().unwrap();
    submit_follow(&config, &location, &follow).unwrap();
    let followed = original_bytes(&config).1;
    append(b"\x40\0\0\0part");
    restore_stopped_saves(&config, &location);
    assert_eq!(original_bytes(&config).1, followed);

    let company = Uuid::new_v4();
    let note = experience_store::Change::save(None, "Synthetic private note".into()).unwrap();
    with_protected_writing(&config, &location, WritingAccess::Write, |owner| {
        route_checks::few_in_each_answer(|| {
            experience_store::commit(owner, company, &|| true, &note)
        })?;
        report_store::prepare_first(owner)
    })
    .unwrap();
    let read_note = || {
        with_protected_writing(&config, &location, WritingAccess::Read, |owner| {
            experience_store::read(owner, company, &|| true)
        })
    };

    let chain = frames(&followed, &prefix);
    let company_store =
        pair_location(&config, &location, &initial, &chain).join("followed-companies.sqlite3");
    let writing = company_store.parent().unwrap().parent().unwrap().to_owned();
    let registry = writing.parent().unwrap().join("applicant-registry.sqlite3");
    // The report pair was only prepared. A stopped first save leaves nothing to
    // restore, so give it committed pages of its own, in place.
    let reports = writing.join("prior-application-reports.sqlite3");
    fs::write(&reports, fs::read(&company_store).unwrap()).unwrap();

    for database in [
        registry,
        company_store,
        writing.join("private-employer-experiences.sqlite3"),
        reports,
    ] {
        for statement in [SYNCED_CHANGE, UNSYNCED_CHANGE] {
            let before = fs::read(&database).unwrap();
            stop_a_save(test, &database, statement);
            restore_stopped_saves(&config, &location);
            assert!(!journal_active(&database), "{}", database.display());
            assert_eq!(
                fs::read(&database).unwrap(),
                before,
                "{}",
                database.display()
            );
            assert_eq!(state(), ApplicantProfileState::Confirmed);
            submit_follow(&config, &location, &follow).unwrap();
            assert_eq!(
                read_note().unwrap().text.as_deref(),
                Some("Synthetic private note")
            );
        }
    }
    println!(
        "\nKAREERO_COMPANY_WRITE_CHECK saves_stopped_inside_a_transaction_are_readable_again_at_the_next_start"
    );
}

/// One confirmed applicant, a goal and what the followed companies page does.
struct StoppedList {
    location: PathBuf,
    config: PathBuf,
    initial: Frame,
    prefix: Vec<u8>,
    goal: Uuid,
}

const SET_UP: &str = "set_up_followed_companies_again";
const FINISH: &str = "finish_followed_companies_save";

impl StoppedList {
    fn confirm() -> Self {
        let (location, config) = isolated_application_paths();
        confirm_with_original_writing(&location, &config);
        let initial = start_frame(&config, &location);
        let prefix = original_bytes(&config).1;
        let goal = goal(&location);
        Self {
            location,
            config,
            initial,
            prefix,
            goal,
        }
    }

    fn fresh(&self) -> ConfirmedFollow {
        input(&self.initial, self.goal).freeze().unwrap()
    }

    fn log(&self) -> Vec<u8> {
        original_bytes(&self.config).1
    }

    fn events(&self) -> Vec<String> {
        events(self.log(), &self.prefix)
    }

    fn writing(&self) -> PathBuf {
        reserved_child(&self.config, &self.location)
            .join(format!("applicant-writing-{}", self.initial.writing_child))
    }

    /// The folder of the latest attempt.
    fn folder(&self) -> PathBuf {
        let chain = frames(&self.log(), &self.prefix);
        let namespace = chain.last().unwrap()["namespace"].as_str().unwrap();
        self.writing()
            .join(format!("followed-companies-{namespace}"))
    }

    fn database(&self) -> PathBuf {
        self.folder().join("followed-companies.sqlite3")
    }

    /// The log, the registry and every file of every company folder.
    fn everything(&self) -> Vec<(PathBuf, Option<Vec<u8>>)> {
        let registry =
            reserved_child(&self.config, &self.location).join("applicant-registry.sqlite3");
        let mut files = vec![journal_of(&registry), registry];
        for folder in fs::read_dir(self.writing()).unwrap() {
            let folder = folder.unwrap().path();
            if folder.is_dir() {
                files.extend(
                    fs::read_dir(folder)
                        .unwrap()
                        .map(|file| file.unwrap().path()),
                );
            }
        }
        files.sort();
        let mut bytes = vec![(PathBuf::new(), Some(self.log()))];
        bytes.extend(files.into_iter().map(|path| {
            let content = fs::read(&path).ok();
            (path, content)
        }));
        bytes
    }

    /// A first follow which the goal leaves as soon as the log ends in `event`.
    fn stop_after(&self, event: &str) -> ConfirmedFollow {
        let follow = self.fresh();
        let left = Cell::new(false);
        let stopped = write_company_follow(
            &self.config,
            &self.location,
            &follow,
            &|_, _| {
                left.set(left.get() || self.events().last().is_some_and(|last| last == event));
                !left.get()
            },
            |_, _, _| panic!("a stopped follow reached its database"),
            |_, _| -> Result<(), _> { panic!("a stopped follow was confirmed") },
        );
        assert!(stopped.is_err() && left.get(), "{event}");
        follow
    }

    /// A first follow whose transaction was rolled back after every file was made.
    fn roll_back(&self) -> ConfirmedFollow {
        let follow = self.fresh();
        let result = write_company_follow(
            &self.config,
            &self.location,
            &follow,
            &|_, _| true,
            |rows, ready, first| {
                follow::save(rows, ready, &follow, first)?;
                Err(PrivateStoreUnavailable)
            },
            |_, _| -> Result<(), _> { panic!("a rolled back follow was confirmed") },
        );
        assert!(result.is_err());
        assert_eq!(self.events().last().unwrap(), "journal_created");
        follow
    }

    fn press(
        &self,
        action: &str,
    ) -> (
        serde_json::Value,
        Result<(), serde_json::Value>,
        serde_json::Value,
    ) {
        let native = FirstApplicantAuthority::new(self.config.clone());
        let (before, acted) =
            crate::saved_goal_entries::company_shelf_and_action(&native, self.goal, Some(action));
        let (result, after) = acted.unwrap();
        (before, result, after)
    }

    /// What the page reads. Reading changes no byte.
    fn shelf(&self) -> serde_json::Value {
        let before = self.everything();
        let native = FirstApplicantAuthority::new(self.config.clone());
        let (shelf, _) =
            crate::saved_goal_entries::company_shelf_and_action(&native, self.goal, None);
        assert!(self.everything() == before, "reading changed a file");
        shelf
    }

    fn set_up(&self, new_entry: bool) {
        let (before, result, after) = self.press(SET_UP);
        assert_eq!(
            before,
            json!({"status":"set_up_again","newEntry":new_entry})
        );
        assert_eq!(result, Ok(()));
        assert_eq!(after, json!({"status":"empty"}));
        // A second press on the finished set up changes nothing.
        let ready = self.everything();
        assert_eq!(self.press(SET_UP).1, Ok(()));
        assert!(self.everything() == ready, "a repeated set up wrote");
    }

    fn offers_nothing(&self) {
        let before = self.everything();
        assert_eq!(self.shelf(), json!({"status":"unusable"}));
        for action in [SET_UP, FINISH] {
            assert_eq!(self.press(action).1, Err(json!("unavailable")), "{action}");
        }
        assert!(self.everything() == before, "a refused action wrote");
    }

    fn assert_listed(&self, shelf: &serde_json::Value) {
        assert_eq!(shelf["status"], "available");
        assert_eq!(shelf["companies"].as_array().unwrap().len(), 1);
        assert_eq!(shelf["companies"][0]["name"], "Alder Works");
    }

    /// Stop a write in the database of the latest attempt, in a second process.
    /// SQLite deletes a journal beside an empty database and makes another, so
    /// the bytes which it leaves go back into the recorded journal file.
    fn stop_in_the_recorded_journal(&self, stop: impl FnOnce(&Path)) {
        let journal = journal_of(&self.database());
        let recorded = self.writing().join("recorded-journal");
        fs::hard_link(&journal, &recorded).unwrap();
        stop(&self.database());
        fs::write(&recorded, fs::read(&journal).unwrap()).unwrap();
        fs::rename(&recorded, &journal).unwrap();
        // A rename onto another name of the same file does nothing.
        let _ = fs::remove_file(&recorded);
    }

    fn refuses(&self, earlier: &[ConfirmedFollow]) {
        let saved = self.everything();
        for follow in earlier {
            assert!(submit_follow(&self.config, &self.location, follow).is_err());
        }
        assert!(self.everything() == saved, "an abandoned request wrote");
    }
}

fn folder_bytes(folder: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut files: Vec<_> = fs::read_dir(folder)
        .unwrap()
        .map(|file| file.unwrap().path())
        .collect();
    files.sort();
    files
        .into_iter()
        .map(|path| {
            let bytes = fs::read(&path).unwrap();
            (path, bytes)
        })
        .collect()
}

#[test]
#[ignore = "needs an isolated account"]
fn set_up_abandons_each_stopped_first_follow_and_a_later_follow_saves() {
    stop_here_when_asked();
    let test = "set_up_abandons_each_stopped_first_follow_and_a_later_follow_saves";
    let list = StoppedList::confirm();

    // The migration stopped: its row and second entry are completed.
    let first = list.stop_after("migration_started");
    list.set_up(false);
    assert_eq!(list.events(), ["migration_started", "migration_settled"]);

    let second = list.stop_after("provisioning_started");
    // A folder which the log does not name is never taken for one of its own.
    let foreign = list.writing().join("followed-companies-copied");
    fs::create_dir(&foreign).unwrap();
    list.offers_nothing();
    fs::remove_dir(&foreign).unwrap();
    list.set_up(true);
    assert_eq!(list.events().last().unwrap(), "set_up_again");

    // A transaction which wrote pages and never committed.
    let third = list.roll_back();
    list.stop_in_the_recorded_journal(|database| stop_a_save(test, database, SYNCED_CHANGE));
    let abandoned = list.folder();
    let kept = folder_bytes(&abandoned);
    list.set_up(true);
    assert!(
        folder_bytes(&abandoned) == kept,
        "the abandoned folder changed"
    );

    let follow = list.fresh();
    submit_follow(&list.config, &list.location, &follow).unwrap();
    list.assert_listed(&list.shelf());
    list.refuses(&[first, second, third]);
    assert!(
        folder_bytes(&abandoned) == kept,
        "the abandoned folder changed"
    );
    assert!(list.log().starts_with(&list.prefix));
    println!(
        "\nKAREERO_COMPANY_WRITE_CHECK set_up_abandons_each_stopped_first_follow_and_a_later_follow_saves"
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn set_up_continues_after_stops_of_the_folder_the_files_and_the_action_itself() {
    stop_here_when_asked();
    let test = "set_up_continues_after_stops_of_the_folder_the_files_and_the_action_itself";
    let list = StoppedList::confirm();

    let first = list.stop_after("directory_created");
    list.set_up(true);
    let second = list.stop_after("main_created");
    // A copy under a recorded name is not the recorded folder or database.
    // The originals stay beside it, under a name which is no company folder.
    let folder = list.folder();
    let aside = list.writing().join("set-aside");
    let move_all = |from: &Path, to: &Path| {
        for file in fs::read_dir(from).unwrap() {
            let file = file.unwrap();
            fs::rename(file.path(), to.join(file.file_name())).unwrap();
        }
    };
    fs::rename(&folder, &aside).unwrap();
    std::os::unix::fs::DirBuilderExt::mode(&mut fs::DirBuilder::new(), 0o700)
        .create(&folder)
        .unwrap();
    move_all(&aside, &folder);
    list.offers_nothing();
    move_all(&folder, &aside);
    fs::remove_dir(&folder).unwrap();
    fs::rename(&aside, &folder).unwrap();
    let original = list.writing().join("set-aside");
    fs::rename(list.database(), &original).unwrap();
    fs::copy(&original, list.database()).unwrap();
    list.offers_nothing();
    fs::rename(&original, list.database()).unwrap();
    // A moved folder offers nothing until it is back.
    let folder = list.folder();
    let moved = list.writing().join("moved-away");
    fs::rename(&folder, &moved).unwrap();
    list.offers_nothing();
    fs::rename(&moved, &folder).unwrap();
    list.set_up(true);

    // The first journal sync of the first follow, before any page.
    let third = list.roll_back();
    list.stop_in_the_recorded_journal(|database| stop_a_first_save(test, database));

    // The action stops after its new entry, before the registry row.
    let before = list.events().len();
    assert!(
        with_original_company_writer(&list.config, &list.location, |writer| {
            writer.set_up_followed_companies(&|| list.events().len() == before)
        })
        .is_err()
    );
    assert_eq!(list.events().len(), before + 1);
    let stopped = list.log();
    list.set_up(false);
    assert!(list.log() == stopped, "completing the row appended");

    submit_follow(&list.config, &list.location, &list.fresh()).unwrap();
    list.assert_listed(&list.shelf());
    list.refuses(&[first, second, third]);
    println!(
        "\nKAREERO_COMPANY_WRITE_CHECK set_up_continues_after_stops_of_the_folder_the_files_and_the_action_itself"
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn a_follow_refused_beside_a_left_folder_is_not_saved_and_offered_again() {
    let list = StoppedList::confirm();
    list.stop_after("directory_created");
    let left = list.folder();
    list.set_up(true);
    assert!(left.is_dir());
    let native = FirstApplicantAuthority::new(list.config.clone());
    // One follow is refused for a moment. Check says that nothing was saved
    // and offers the retry, which saves.
    crate::saved_goal_entries::assert_direct_company_follow(
        &list.config,
        &list.location,
        &native,
        list.goal,
        goal(&list.location),
    );
    println!(
        "\nKAREERO_COMPANY_WRITE_CHECK a_follow_refused_beside_a_left_folder_is_not_saved_and_offered_again"
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn finish_completes_a_saved_first_follow_without_following_again() {
    stop_here_when_asked();
    let test = "finish_completes_a_saved_first_follow_without_following_again";
    let list = StoppedList::confirm();
    let follow = list.fresh();
    let confirmations = Cell::new(0);
    // The commit succeeds and the registry is never told.
    let lost = write_company_follow(
        &list.config,
        &list.location,
        &follow,
        &|_, _| true,
        |rows, ready, first| follow::save(rows, ready, &follow, first),
        |rows, ready| {
            confirmations.set(confirmations.get() + 1);
            if confirmations.get() == 2 {
                return Err(PrivateStoreUnavailable);
            }
            confirm(rows, ready, &follow)
        },
    );
    assert!(lost.is_err());
    assert_eq!(list.events().last().unwrap(), "journal_created");
    let database = fs::read(list.database()).unwrap();
    let unfinished = json!({"status":"unfinished_first_follow"});
    assert_eq!(list.shelf(), unfinished);
    let saved = list.everything();
    assert_eq!(list.press(SET_UP).1, Err(json!("unavailable")));
    assert!(list.everything() == saved, "a saved company was abandoned");

    // A saved outcome which is not the one recorded for this first follow. It
    // agrees with itself, so only the record of the first follow tells.
    let pair = pair_bytes(&list.database());
    let mut other = input(&list.initial, list.goal);
    other.request = follow.request();
    other.reason = "Another synthetic reason".into();
    let other = other.freeze().unwrap();
    edit_controlled_company_pair(&list.folder(), |rows| {
        rows.execute(
            "UPDATE followed_company_follows SET reason=?1",
            [other.reason()],
        )?;
        rows.execute(
            "UPDATE followed_company_follow_outcomes SET intent_digest=?1",
            [other.intent_digest().as_slice()],
        )?;
        Ok(())
    });
    list.offers_nothing();
    write_pair_back(&list.database(), &pair);
    // A later save which stopped in a list that never became ready.
    list.stop_in_the_recorded_journal(|database| stop_a_save(test, database, SYNCED_CHANGE));
    list.offers_nothing();
    write_pair_back(&list.database(), &pair);

    let (before, result, after) = list.press(FINISH);
    assert_eq!((before, result), (unfinished.clone(), Ok(())));
    list.assert_listed(&after);
    assert_eq!(list.events().last().unwrap(), "ready");
    assert!(fs::read(list.database()).unwrap() == database);
    let finished = list.everything();
    let replayed = write_company_follow(
        &list.config,
        &list.location,
        &follow,
        &|_, _| true,
        |_, _, _| panic!("the saved request ran again"),
        |rows, ready| confirm(rows, ready, &follow),
    );
    assert_eq!(replayed.unwrap(), REASON);
    assert_eq!(list.press(FINISH).1, Ok(()));
    assert!(list.everything() == finished, "a finished list changed");

    // The same state after the registry was told and before the last entry.
    let log = list.log();
    let chain = log.len() - list.prefix.len() - b"kareero-company-lifecycle-v1\n".len();
    let mut last = list.prefix.len() + b"kareero-company-lifecycle-v1\n".len();
    let end = last + chain;
    loop {
        let length = u32::from_le_bytes(log[last..last + 4].try_into().unwrap()) as usize;
        if last + 36 + length == end {
            break;
        }
        last += 36 + length;
    }
    fs::OpenOptions::new()
        .write(true)
        .open(
            list.config
                .join("applicant-enrollment")
                .join("applicant-preparation.log"),
        )
        .unwrap()
        .set_len(last as u64)
        .unwrap();
    assert_eq!(list.events().last().unwrap(), "journal_created");
    // The registry says ready beside two empty files: a company was lost, so
    // the list is never set up again.
    let pair = pair_bytes(&list.database());
    fs::write(list.database(), []).unwrap();
    fs::write(journal_of(&list.database()), []).unwrap();
    list.offers_nothing();
    write_pair_back(&list.database(), &pair);
    let (before, result, after) = list.press(FINISH);
    assert_eq!((before, result), (unfinished, Ok(())));
    list.assert_listed(&after);
    assert!(list.log() == log, "the finished log differs");
    println!(
        "\nKAREERO_COMPANY_WRITE_CHECK finish_completes_a_saved_first_follow_without_following_again"
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn finish_undoes_a_stopped_later_save_and_a_damaged_ready_list_offers_nothing() {
    stop_here_when_asked();
    let test = "finish_undoes_a_stopped_later_save_and_a_damaged_ready_list_offers_nothing";
    let list = StoppedList::confirm();
    submit_follow(&list.config, &list.location, &list.fresh()).unwrap();
    let database = list.database();
    let saved = pair_bytes(&database);
    let log = list.log();

    stop_a_save(test, &database, SYNCED_CHANGE);
    let (before, result, after) = list.press(FINISH);
    assert_eq!(
        (before, result),
        (json!({"status":"unfinished_save"}), Ok(()))
    );
    list.assert_listed(&after);
    assert!(!journal_active(&database));
    assert!(fs::read(&database).unwrap() == saved.0.clone().unwrap());
    assert!(list.log() == log);
    let saved = pair_bytes(&database);

    // An emptied database beside an active journal, which SQLite would delete.
    stop_a_save(test, &database, SYNCED_CHANGE);
    let interrupted = pair_bytes(&database);
    fs::OpenOptions::new()
        .write(true)
        .open(&database)
        .unwrap()
        .set_len(0)
        .unwrap();
    // A start leaves both files of these two alone.
    let start = || {
        let before = pair_bytes(&database);
        crate::applicant_enrollment_bootstrap::linux::anchor::restore_stopped_saves(
            &list.config,
            &list.location,
        );
        assert!(
            pair_bytes(&database) == before,
            "a recorded journal changed"
        );
    };
    start();
    list.offers_nothing();
    // An active journal which records no pages would cut the list to nothing.
    write_pair_back(&database, &interrupted);
    let mut journal = interrupted.1.clone().unwrap();
    journal[16..20].fill(0);
    fs::write(journal_of(&database), journal).unwrap();
    start();
    list.offers_nothing();
    // The registry says ready beside two empty files.
    fs::write(&database, []).unwrap();
    fs::write(journal_of(&database), []).unwrap();
    list.offers_nothing();
    write_pair_back(&database, &saved);
    list.assert_listed(&list.shelf());
    println!(
        "\nKAREERO_COMPANY_WRITE_CHECK finish_undoes_a_stopped_later_save_and_a_damaged_ready_list_offers_nothing"
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn a_full_company_log_offers_no_further_set_up() {
    use crate::applicant_enrollment_bootstrap::linux::anchor::{
        report_store::experience_store, route_checks,
    };
    let list = StoppedList::confirm();
    list.stop_after("migration_started");
    list.set_up(false);
    let mut attempts = 0;
    let full = loop {
        list.stop_after("provisioning_started");
        if list.shelf() == json!({"status":"unusable"}) {
            break list.log();
        }
        assert_eq!(list.press(SET_UP).1, Ok(()));
        attempts += 1;
        assert!(attempts < 40, "the log never filled");
    };
    assert!(attempts >= 2);
    list.offers_nothing();
    assert!(list.log() == full);
    // The long log leaves the profile and its other private stores usable.
    let company = Uuid::new_v4();
    let note = experience_store::Change::save(None, "Synthetic private note".into()).unwrap();
    with_protected_writing(
        &list.config,
        &list.location,
        WritingAccess::Write,
        |owner| {
            route_checks::few_in_each_answer(|| {
                experience_store::commit(owner, company, &|| true, &note)
            })
        },
    )
    .unwrap();
    println!("\nKAREERO_COMPANY_WRITE_CHECK a_full_company_log_offers_no_further_set_up");
}
