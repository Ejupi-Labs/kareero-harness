use super::*;
use crate::{
    applicant_enrollment_bootstrap::linux::{
        anchor::write_company_follow,
        company_consent::{ConfirmedFollow, FollowInput, OwnerBinding, ReviewedObservation},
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
            channel: None,
        },
    }
}

fn save(rows: &PreparedRows<'_>, follow: &ConfirmedFollow) -> Result<(), PrivateStoreUnavailable> {
    let [company, association, observation] = std::array::from_fn(|_| Uuid::new_v4());
    let mut digest = Sha256::new();
    digest.update(b"kareero-company-observation-v1\0");
    digest.update(
        serde_json::to_vec(&(
            observation.simple().to_string(),
            association.simple().to_string(),
            company.simple().to_string(),
            URL,
            URL,
            "Alder Works",
            DATE,
            None::<String>,
            EXCERPT,
            hex(&BODY),
            PROOF,
            None::<String>,
            None::<String>,
            None::<String>,
            None::<String>,
        ))
        .unwrap(),
    );
    let evidence: [u8; 32] = digest.finalize().into();
    rows.execute(
        "INSERT INTO followed_company_identities VALUES (?1,'Alder Works','alder.example',NULL,?2)",
        rusqlite::params![company.as_bytes().as_slice(), PROOF],
    )?;
    rows.execute(
        "INSERT INTO followed_company_follows VALUES (?1,?2,?3,?4,?5,?5,'confirmed')",
        rusqlite::params![
            association.as_bytes().as_slice(),
            follow.goal().as_bytes().as_slice(),
            company.as_bytes().as_slice(),
            REASON,
            observation.as_bytes().as_slice()
        ],
    )?;
    rows.execute(
        "INSERT INTO followed_company_observations VALUES (?1,?2,?3,?4,?4,'Alder Works',?5,NULL,?6,?7,?8,NULL,NULL,NULL,NULL,?9)",
        rusqlite::params![observation.as_bytes().as_slice(), association.as_bytes().as_slice(), company.as_bytes().as_slice(), URL, DATE, EXCERPT, BODY.as_slice(), PROOF, evidence.as_slice()],
    )?;
    rows.execute(
        "INSERT INTO followed_company_follow_outcomes VALUES (?1,?2,?3,?4,?5,?6,'saved')",
        rusqlite::params![
            follow.request().as_bytes().as_slice(),
            follow.goal().as_bytes().as_slice(),
            company.as_bytes().as_slice(),
            association.as_bytes().as_slice(),
            observation.as_bytes().as_slice(),
            follow.intent_digest().as_slice()
        ],
    )?;
    Ok(())
}

fn confirm(
    rows: &PreparedRows<'_>,
    follow: &ConfirmedFollow,
) -> Result<String, PrivateStoreUnavailable> {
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
fn explicit_follow_provisions_one_original_and_a_later_owner_read_recovers_it() {
    let Some((location, config)) = isolated_application_paths() else {
        return;
    };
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
        |rows, _, first| {
            assert!(first);
            attempts.set(attempts.get() + 1);
            save(rows, &follow)
        },
        |rows, _| confirm(rows, &follow),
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
        |rows, _| confirm(rows, &follow),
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
    println!(
        "\nKAREERO_COMPANY_WRITE_CHECK explicit_follow_provisions_one_original_and_a_later_owner_read_recovers_it"
    );
}

#[test]
fn rolled_back_first_follow_leaves_an_unconfirmed_original_and_never_replays() {
    let Some((location, config)) = isolated_application_paths() else {
        return;
    };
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
        |rows, _, first| {
            assert!(first);
            save(rows, &follow)?;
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
        json!({"status":"unavailable"}),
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
fn settled_unused_company_namespace_recovers_one_exact_follow_after_reply_loss() {
    let Some((location, config)) = isolated_application_paths() else {
        return;
    };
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
        |rows, _, first| {
            assert!(first);
            save(rows, &follow)
        },
        |rows, _| {
            let opened = expected_openings.get() + 1;
            expected_openings.set(opened);
            let reason = confirm(rows, &follow)?;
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
        |rows, _| confirm(rows, &follow),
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

fn withdraw_at_frame(expected: usize) -> bool {
    let Some((location, config)) = isolated_application_paths() else {
        return false;
    };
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
    let attested = if expected == 2 {
        "empty"
    } else {
        "unavailable"
    };
    let native = FirstApplicantAuthority::new(config.clone());
    crate::saved_goal_entries::assert_company_shelf_wire(
        &location,
        &native,
        goal,
        json!({"status":attested}),
        false,
    );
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
    true
}

macro_rules! withdrawal_after_frame {
    ($name:ident, $frame:literal) => {
        #[test]
        fn $name() {
            if withdraw_at_frame($frame) {
                println!(concat!("\nKAREERO_COMPANY_WRITE_CHECK ", stringify!($name)));
            }
        }
    };
}

withdrawal_after_frame!(withdraw_after_company_migration_start, 1);
withdrawal_after_frame!(withdraw_after_company_migration_settlement, 2);
withdrawal_after_frame!(withdraw_after_company_provisioning_start, 3);
withdrawal_after_frame!(withdraw_after_company_directory_creation, 4);
withdrawal_after_frame!(withdraw_after_company_main_creation, 5);
