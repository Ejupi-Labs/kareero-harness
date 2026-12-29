//! Run only under an independently admitted nonroot fixture owner on native Linux.
//! No path, witness, database, saved operation or decision is supplied by the parent.
use super::{original_export_journeys as journeys, *};
use crate::applicant_enrollment_bootstrap::linux::{
    Unconfirmed,
    anchor::workspace_birth::{
        MaterialsOwner, create_for_materials, run_materials_creator, with_materials,
    },
};
use original_export::{Milestone, check_origin, verify};
use std::{
    io::Write,
    os::{
        fd::AsRawFd,
        unix::fs::{MetadataExt, OpenOptionsExt},
    },
    path::PathBuf,
};

const EXERCISE: &str = "KAREERO_ORIGINAL_MATERIALS_CASE";
const SCOPE: &str = "KAREERO_ORIGINAL_MATERIALS_SCOPE";
const ACTOR: &str = "campaign_materials::draft_order::tests::original_processes::controlled_actor";
const INTERRUPTED: i32 = 76;
const RECEIPTS: &str = "test-receipts.json";
const INPUT: &str = "test-request.json";

fn put(root: &Path, leaf: &str, value: &impl Serialize) {
    // These are synthetic inputs to the public lookup route, never native authority.
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(root.join(leaf))
        .unwrap();
    file.write_all(&serde_json::to_vec(value).unwrap()).unwrap();
    file.sync_all().unwrap();
    fs::File::open(root).unwrap().sync_all().unwrap();
}

fn get<T: DeserializeOwned>(root: &Path, leaf: &str) -> T {
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(root.join(leaf))
        .unwrap();
    let info = file.metadata().unwrap();
    assert!(info.is_file() && info.nlink() == 1 && info.len() <= 65536);
    serde_json::from_reader(file.take(65537)).unwrap()
}

fn control(owner: &MaterialsOwner<'_>) -> PathBuf {
    PathBuf::from(format!(
        "/proc/self/fd/{}/saved-cv-materials",
        owner.configuration().as_raw_fd()
    ))
}

type Snapshot = Vec<(PathBuf, u64, u64, u32, Vec<u8>)>;

fn inventory(root: &Path) -> Snapshot {
    fn walk(path: &Path, result: &mut Snapshot) {
        for entry in fs::read_dir(path).unwrap() {
            let path = entry.unwrap().path();
            let stat = fs::symlink_metadata(&path).unwrap();
            assert!(stat.is_file() || stat.is_dir());
            let bytes = if stat.is_file() {
                fs::read(&path).unwrap()
            } else {
                Vec::new()
            };
            result.push((path.clone(), stat.dev(), stat.ino(), stat.mode(), bytes));
            if stat.is_dir() {
                walk(&path, result);
            }
        }
    }
    let mut result = Vec::new();
    if root.try_exists().unwrap() {
        walk(root, &mut result);
    }
    result.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    result
}

fn assert_passive(owner: &MaterialsOwner<'_>, read: impl FnOnce()) {
    let files = inventory(owner.workspace());
    let controls = inventory(&control(owner));
    read();
    assert!(
        files == inventory(owner.workspace()),
        "a read changed the workspace"
    );
    assert!(
        controls == inventory(&control(owner)),
        "a read changed Materials evidence"
    );
}

// Execute only after the issuer has admitted this child, with the original
// workspace still held. Exit without unwinding to test a real process loss.
fn stop_here(_: Milestone) {
    std::process::exit(INTERRUPTED);
}

fn lose_response(owner: &MaterialsOwner<'_>, step: Milestone) {
    let (reviews, input) = journeys::first(owner, false);
    put(owner.workspace(), INPUT, &input);
    let _ = original_export::save_observed(owner, &reviews, input, &|now| {
        if now == step {
            stop_here(now);
        }
    });
    panic!("expected an interrupted Save");
}

fn check_after_loss(owner: &MaterialsOwner<'_>, step: Milestone) {
    use Milestone::*;
    let root = owner.workspace();
    if step.during_creation() {
        assert_eq!(check_origin(owner).is_ok(), step == StoreSettled);
        return;
    }
    let input: ExportInput = get(root, INPUT);
    let answer = check_file(root, input.clone());
    if !matches!(step, Imported | Completed) {
        // The SQLite journal may need recovery after interruption. Never initiate it.
        assert!(!answer.is_ok_and(|check| check.document.is_some()));
        assert!(
            !control(owner)
                .join(input.revision.operation_id.to_string())
                .join("completed.json")
                .exists()
        );
        return;
    }
    let receipt = ExportReceipt {
        binding: input.binding(),
        revision: input.revision.clone(),
        document: answer.unwrap().document.expect("the original Word file"),
        origin: FileOrigin::Generated {
            review: input.revision.clone(),
        },
    };
    assert_eq!(
        verify(owner, SavedCvEntry::Receipt(&receipt)).is_ok(),
        step == Completed
    );
    let (again, proof) = original_export::save(owner, &Reviews::default(), input);
    assert!(again.is_ok_and(|saved| saved.document == receipt.document));
    assert_eq!(proof.is_ok(), step == Completed);
    assert_eq!(
        verify(owner, SavedCvEntry::Receipt(&receipt)).is_ok(),
        step == Completed
    );
}

fn swap(path: &Path) {
    let bytes = fs::read(path).unwrap();
    fs::rename(path, path.with_extension("prior")).unwrap();
    let mut copy = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .unwrap();
    copy.write_all(&bytes).unwrap();
    copy.sync_all().unwrap();
}

fn attempt_substitution(owner: &MaterialsOwner<'_>, case: &str) {
    let receipts: Vec<ExportReceipt> = get(owner.workspace(), RECEIPTS);
    let entry = SavedCvEntry::Receipt(&receipts[0]);
    assert!(verify(owner, entry).is_ok());
    let record = control(owner).join(receipts[0].revision.operation_id.to_string());
    match case {
        "another-file" => swap(&owner.workspace().join(crate::campaign_materials::FILE)),
        "missing-publication" => fs::remove_file(record.join("completed.json")).unwrap(),
        "copied-publication" => {
            let path = record.join("completed.json");
            swap(&path);
            fs::remove_file(path.with_extension("prior")).unwrap();
        }
        "altered-claim" => {
            let path = record.join("claimed.json");
            let mut bytes = fs::read(&path).unwrap();
            let index = bytes.len() / 2;
            bytes[index] ^= 1;
            fs::write(path, bytes).unwrap();
        }
        "no-origin" => fs::remove_file(control(owner).join("origin-settled.json")).unwrap(),
        _ => panic!("unknown controlled substitution"),
    }
    assert!(verify(owner, entry).is_err());
}

fn controlled_case(scope: Uuid, case: &str) -> Result<(), Unconfirmed> {
    let (purpose, detail) = case.split_once('/').ok_or(Unconfirmed)?;
    if purpose == "create" {
        let fresh = create_for_materials(scope)?;
        return with_materials(scope, true, |owner| {
            let root = owner.workspace();
            match detail {
                "empty" | "earlier" => {
                    let path = root.join(crate::campaign_materials::FILE);
                    if detail == "empty" {
                        fs::OpenOptions::new()
                            .create_new(true)
                            .mode(0o600)
                            .write(true)
                            .open(path)
                            .unwrap()
                            .sync_all()
                            .unwrap();
                    } else {
                        drop(store(root, true).unwrap().unwrap());
                    }
                    assert_passive(owner, || {
                        assert!(original_export::create(owner, fresh).is_err())
                    });
                    assert!(check_origin(owner).is_err());
                    return Ok(());
                }
                "race" => {
                    let result = original_export::create_observed(owner, fresh, &|step| {
                        if step != Milestone::ReservedStore {
                            return;
                        }
                        fs::OpenOptions::new()
                            .write(true)
                            .create_new(true)
                            .mode(0o600)
                            .open(root.join(crate::campaign_materials::FILE))
                            .unwrap()
                            .sync_all()
                            .unwrap();
                    });
                    assert!(result.is_err());
                    assert_eq!(
                        fs::metadata(root.join(crate::campaign_materials::FILE))
                            .unwrap()
                            .len(),
                        0
                    );
                    assert!(check_origin(owner).is_err());
                    return Ok(());
                }
                "campaign" | "panta" => {
                    original_export::create(owner, fresh)?;
                    check_origin(owner)?;
                    let saved = journeys::issue(owner, detail == "panta");
                    put(root, RECEIPTS, &saved);
                }
                name => {
                    let step = Milestone::named(name).ok_or(Unconfirmed)?;
                    if step.during_creation() {
                        let _ = original_export::create_observed(owner, fresh, &|now| {
                            if now == step {
                                stop_here(now);
                            }
                        });
                        panic!("expected an interrupted store establishment");
                    }
                    original_export::create(owner, fresh)?;
                    lose_response(owner, step);
                }
            }
            Ok(())
        });
    }
    if purpose == "replace" {
        // Replacement invalidates even the live owner. Require both the
        // specific inner refusal and loss of that exact held operation.
        let mut exercised = false;
        let result = with_materials(scope, true, |owner| {
            attempt_substitution(owner, detail);
            assert!(owner.recheck().is_err());
            exercised = true;
            Ok(())
        });
        assert!(exercised && result.is_err());
        return Ok(());
    }
    with_materials(scope, purpose == "after-loss", |owner| {
        assert_passive(owner, || match purpose {
            "recover" => {
                let receipts: Vec<ExportReceipt> = get(owner.workspace(), RECEIPTS);
                journeys::recover(owner, &receipts);
            }
            "refuse" => {
                let receipts: Vec<ExportReceipt> = get(owner.workspace(), RECEIPTS);
                for receipt in &receipts {
                    assert!(verify(owner, SavedCvEntry::Receipt(receipt)).is_err());
                }
            }
            "no-origin" => assert!(check_origin(owner).is_err()),
            "after-loss" => check_after_loss(owner, Milestone::named(detail).unwrap()),
            _ => panic!("unknown controlled operation"),
        });
        Ok(())
    })
}

#[test]
#[ignore = "controlled child only with an independently held nonroot fixture"]
fn controlled_actor() {
    let scope = Uuid::parse_str(&std::env::var(SCOPE).unwrap()).unwrap();
    let case = std::env::var(EXERCISE).unwrap();
    use crate::applicant_enrollment_bootstrap::linux::anchor::workspace_birth::observation;
    observation::at_start(scope, &case);
    controlled_case(scope, &case).expect("a confirmed native account and held workspace");
    observation::at_end(scope, &case);
    println!("ORIGINAL_MATERIALS_CASE_COMPLETE");
}

fn actor(scope: Uuid, case: &str) -> Command {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args(["--exact", ACTOR, "--ignored", "--nocapture"])
        .env(SCOPE, scope.to_string())
        .env(EXERCISE, case);
    command
}

fn assert_finished(output: Output) {
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8_lossy(&output.stdout)
            .matches("ORIGINAL_MATERIALS_CASE_COMPLETE")
            .count(),
        1
    );
}

fn start(case: &str, interrupted: bool) -> Uuid {
    let scope = Uuid::new_v4();
    let mut command = actor(scope, &format!("create/{case}"));
    let output = run_materials_creator(scope, &mut command).unwrap();
    if interrupted {
        assert_eq!(output.status.code(), Some(INTERRUPTED));
    } else {
        assert_finished(output);
    }
    scope
}

fn cold(scope: Uuid, case: &str) {
    assert_finished(actor(scope, case).output().unwrap());
}

#[test]
#[ignore = "requires a disposable nonroot native Linux account, same-image actors and physical file handles"]
fn campaign_and_panta_retain_each_original_across_new_processes() {
    for case in ["campaign", "panta"] {
        let scope = start(case, false);
        cold(scope, "recover/first");
        cold(scope, "recover/again");
    }
}

#[test]
#[ignore = "requires controlled workspace creation on a disposable native Linux account"]
fn earlier_files_and_an_exclusive_create_winner_do_not_become_originals() {
    for case in ["empty", "earlier", "race"] {
        let scope = start(case, false);
        cold(scope, "no-origin/first");
    }
}

#[test]
#[ignore = "requires a disposable nonroot Linux fixture with independently inspected disk evidence"]
fn replacements_and_incomplete_records_stay_unconfirmed_after_restart() {
    for change in [
        "another-file",
        "copied-publication",
        "missing-publication",
        "altered-claim",
        "no-origin",
    ] {
        let scope = start("campaign", false);
        cold(scope, "recover/before-change");
        cold(scope, &format!("replace/{change}"));
        cold(scope, "refuse/after-change");
    }
}

#[test]
#[ignore = "requires deliberately interrupted native child processes inside a disposable nonroot Linux fixture"]
fn interrupted_materials_do_not_publish_or_repair_their_own_evidence() {
    for step in Milestone::ALL {
        let name = format!("{step:?}");
        let scope = start(&name, true);
        cold(scope, &format!("after-loss/{name}"));
        cold(scope, &format!("after-loss/{name}"));
    }
}

#[derive(Debug, PartialEq, Eq)]
enum PublishedAction {
    Issue {
        panta: bool,
        sample: journeys::Sample,
    },
    Recover(journeys::Sample),
}

impl PublishedAction {
    fn parse(name: &str) -> Option<Self> {
        use journeys::Sample::{Flowing, Short};
        Some(match name {
            "issue-campaign" => Self::Issue {
                panta: false,
                sample: Short,
            },
            "issue-panta" => Self::Issue {
                panta: true,
                sample: Short,
            },
            "issue-campaign-multipage" => Self::Issue {
                panta: false,
                sample: Flowing,
            },
            "recover" => Self::Recover(Short),
            "recover-campaign-multipage" => Self::Recover(Flowing),
            _ => return None,
        })
    }
}

/// Separate admission from the existing controlled birth actors. The ordinary
/// published root must already exist and belong to this disposable account.
#[test]
#[ignore = "requires an independently admitted disposable ordinary publication account"]
fn published_save_actor() {
    use crate::applicant_enrollment_bootstrap::linux::anchor::workspace_birth::ordinary::require_disposable_publication_account;
    use std::io::{self, BufRead};

    require_disposable_publication_account().unwrap();
    {
        let mut output = io::stdout().lock();
        writeln!(output, "PUBLISHED_MATERIALS_CASE_READY").unwrap();
        output.flush().unwrap();
    }
    let mut reply = String::new();
    io::stdin().lock().take(18).read_line(&mut reply).unwrap();
    assert!(reply == "continue\n");
    require_disposable_publication_account().unwrap();
    let root = dirs::data_local_dir()
        .unwrap()
        .join("com.ejupilabs.kareero");
    let action = std::env::var("KAREERO_PUBLISHED_MATERIALS_CASE").unwrap();
    match PublishedAction::parse(&action).expect("known published Materials operation") {
        PublishedAction::Issue { panta, sample } => {
            let receipts = journeys::issue_published(&root, panta, sample);
            put(&root, RECEIPTS, &receipts);
        }
        PublishedAction::Recover(sample) => {
            use crate::applicant_enrollment_bootstrap::linux::anchor::workspace_birth::ordinary::with_published_materials;
            with_published_materials(&root, false, |owner| {
                let receipts: Vec<ExportReceipt> = get(owner.workspace(), RECEIPTS);
                journeys::recover_sample(owner, &receipts, sample);
            })
            .expect("read the original four versions under the published owner");
        }
    }
    let mut output = io::stdout().lock();
    writeln!(output, "PUBLISHED_MATERIALS_CASE_COMPLETE").unwrap();
    output.flush().unwrap();
}

#[test]
#[ignore = "requires an independently admitted ordinary saved original and external reservation supervisor"]
fn published_reservation_writer_actor() {
    use crate::applicant_enrollment_bootstrap::linux::anchor::workspace_birth::ordinary::require_disposable_publication_account;
    require_disposable_publication_account().unwrap();
    super::reservation_writer_pause("WRITER READY");
    let root = dirs::data_local_dir()
        .unwrap()
        .join("com.ejupilabs.kareero");
    let receipts: Vec<ExportReceipt> = get(&root, RECEIPTS);
    assert_eq!(receipts.len(), 4);
    let route = std::env::var("KAREERO_INSPECTION_WRITER_CASE").unwrap();
    let order = std::env::var("KAREERO_INSPECTION_WRITER_ORDER").unwrap();
    if matches!(route.as_str(), "draft-file" | "published-file") {
        if order == "cold" {
            journeys::cold_later_file(&root, &receipts, &route);
        } else {
            journeys::qualify_later_file(&root, &receipts, &route, &order);
        }
    } else {
        journeys::qualify_writer(&root, &receipts, &route, &order);
    }
    println!("RESERVATION WRITER COMPLETE");
}

#[test]
fn only_the_disposable_flowing_campaign_has_a_distinct_issue_and_recovery() {
    use PublishedAction::{Issue, Recover};
    use journeys::Sample;

    for (name, action) in [
        (
            "issue-campaign",
            Issue {
                panta: false,
                sample: Sample::Short,
            },
        ),
        (
            "issue-panta",
            Issue {
                panta: true,
                sample: Sample::Short,
            },
        ),
        ("recover", Recover(Sample::Short)),
        (
            "issue-campaign-multipage",
            Issue {
                panta: false,
                sample: Sample::Flowing,
            },
        ),
        ("recover-campaign-multipage", Recover(Sample::Flowing)),
    ] {
        assert_eq!(PublishedAction::parse(name), Some(action));
    }
    for invalid in [
        "",
        "issue-panta-multipage",
        "recover-multipage",
        "issue-campaign-multipage ",
        "issue-campaign-short",
        "recover-campaign",
    ] {
        assert_eq!(PublishedAction::parse(invalid), None);
    }
}
