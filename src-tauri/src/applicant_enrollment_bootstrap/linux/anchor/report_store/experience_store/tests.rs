use super::*;
use crate::{
    applicant_enrollment_commands::NamedEnrollmentResult,
    applicant_enrollment_review::{
        ApplicantSetupReviews, ReviewAction, ReviewStatus, local_letter_test_owner,
    },
    recorded_object::renumbered_disk,
};
use std::os::unix::fs::OpenOptionsExt;

const OWNER: &str = "private-employer-experiences.owner";
const SPENT: &str = "private-employer-experiences.spent";
const MAIN: &str = "private-employer-experiences.sqlite3";
const JOURNAL: &str = "private-employer-experiences.sqlite3-journal";

struct Fixture {
    profile: PathBuf,
    config: PathBuf,
    writing: PathBuf,
}

impl Fixture {
    fn enroll(with_writing: bool) -> Self {
        let (profile, config) = local_letter_test_owner::isolated_location();
        let reviews = ApplicantSetupReviews::default();
        let ReviewStatus::Generation { generation } =
            reviews.review(ReviewAction::ReadGeneration, None)
        else {
            panic!("expected unreviewed enrollment");
        };
        let request = serde_json::from_value(serde_json::json!({
            "predecessor": generation,
            "requestId": Uuid::new_v4(),
        }))
        .unwrap();
        let display_name = "Synthetic applicant".into();
        let action = if with_writing {
            ReviewAction::ReviewNamedNewForWriting {
                request,
                display_name,
            }
        } else {
            ReviewAction::ReviewNamedNew {
                request,
                display_name,
            }
        };
        let ReviewStatus::NamedProposal { presentation } =
            reviews.review_for_window(action, Some(&profile), Some(&config))
        else {
            panic!("expected original applicant review");
        };
        let result = if with_writing {
            reviews
                .confirm_named_with_writing(&config, &profile, presentation.review_id)
                .0
        } else {
            reviews.confirm_named(&config, &profile, presentation.review_id)
        };
        assert!(matches!(
            result,
            NamedEnrollmentResult::Confirmed {
                restart_verified: true,
                ..
            }
        ));
        let writing = with_protected_writing(&config, &profile, WritingAccess::Read, |owner| {
            Ok(owner.workspace_location.join(&owner.writing_name))
        })
        .unwrap();
        Self {
            profile,
            config,
            writing,
        }
    }

    fn account(&self, leaf: &str) -> PathBuf {
        self.config.join("applicant-enrollment").join(leaf)
    }

    fn read(&self, company: Uuid) -> Result<Current, Unconfirmed> {
        with_protected_writing(&self.config, &self.profile, WritingAccess::Read, |owner| {
            read(owner, company, &|| true)
        })
    }

    fn commit(&self, company: Uuid, change: &Change) -> Result<CommitOutcome, Unconfirmed> {
        with_protected_writing(&self.config, &self.profile, WritingAccess::Write, |owner| {
            commit(owner, company, &|| true, change)
        })
    }
}

#[test]
#[ignore = "needs an isolated account"]
fn private_experience_first_save_and_editor_revisions_are_independent() {
    let fixture = Fixture::enroll(false);
    let company = Uuid::new_v4();
    let namesake = Uuid::new_v4();
    let owner = std::fs::read(fixture.account(OWNER)).unwrap();
    let exclusion = std::fs::read(fixture.account("employer-exclusions.owner")).unwrap();
    let report = std::fs::read(fixture.account("prior-application-reports.owner")).unwrap();
    let absent = fixture.read(company).unwrap();
    assert_eq!(absent.revision, None);
    assert_eq!(absent.text, None);
    for text in ["  \n\t", "valid\0suffix", "unexpected\u{7f}"] {
        assert!(Change::save(None, text.into()).is_err());
    }
    assert!(Change::save(None, "🦀".repeat(1025)).is_err());

    let retired = Change::save(None, "Retired editor".into()).unwrap();
    assert!(
        with_protected_writing(
            &fixture.config,
            &fixture.profile,
            WritingAccess::Write,
            |owner| { commit(owner, company, &|| false, &retired) }
        )
        .is_err()
    );
    assert_eq!(std::fs::read(fixture.account(OWNER)).unwrap(), owner);
    assert!(!fixture.account(SPENT).exists());
    assert!(!fixture.writing.join(MAIN).exists());
    assert!(!fixture.writing.join(JOURNAL).exists());

    let first = Change::save(None, "Synthetic note\n\t🦀".into()).unwrap();
    let stale = Change::save(None, "Synthetic note\n\t🦀".into()).unwrap();
    assert!(matches!(
        fixture.commit(company, &first),
        Ok(CommitOutcome::Recorded(_))
    ));
    assert!(fixture.account(SPENT).exists());
    assert!(fixture.writing.join(MAIN).is_file() && fixture.writing.join(JOURNAL).is_file());
    let reread = fixture.read(company).unwrap();
    assert!(first.confirms(&reread));
    assert!(!stale.confirms(&reread));
    assert!(matches!(
        fixture.commit(company, &stale),
        Ok(CommitOutcome::Conflict)
    ));
    assert_eq!(fixture.read(namesake).unwrap().revision, None);

    let edit = Change::save(reread.revision, "Synthetic edit".into()).unwrap();
    assert!(matches!(
        fixture.commit(company, &edit),
        Ok(CommitOutcome::Recorded(_))
    ));
    let removal = Change::remove(edit.revision());
    assert!(matches!(
        fixture.commit(company, &removal),
        Ok(CommitOutcome::Recorded(_))
    ));
    let removed = fixture.read(company).unwrap();
    assert_eq!(removed.text, None);
    assert!(removal.confirms(&removed));
    assert!(!edit.confirms(&removed));
    assert!(matches!(
        fixture.commit(company, &edit),
        Ok(CommitOutcome::Conflict)
    ));
    assert_eq!(
        std::fs::read(fixture.account("employer-exclusions.owner")).unwrap(),
        exclusion
    );
    assert_eq!(
        std::fs::read(fixture.account("prior-application-reports.owner")).unwrap(),
        report
    );
    println!(
        "KAREERO_PRIVATE_EXPERIENCE_CHECK private_experience_first_save_and_editor_revisions_are_independent"
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn private_experience_missing_or_substituted_witness_never_provisions() {
    let fixture = Fixture::enroll(true);
    let company = Uuid::new_v4();
    assert_eq!(fixture.read(company).unwrap().revision, None);
    let save = Change::save(None, "Synthetic note".into()).unwrap();
    assert!(matches!(
        fixture.commit(company, &save),
        Ok(CommitOutcome::Recorded(_))
    ));

    let journal = fixture.writing.join(JOURNAL);
    let original = journal.with_extension("before");
    std::fs::rename(&journal, &original).unwrap();
    assert!(fixture.read(company).is_err());
    assert!(fixture.commit(company, &save).is_err());
    let copy = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&journal)
        .unwrap();
    std::io::copy(&mut std::fs::File::open(original).unwrap(), &mut &copy).unwrap();
    drop(copy);
    assert!(fixture.read(company).is_err());
    assert!(fixture.commit(company, &save).is_err());
    std::fs::remove_file(fixture.account(OWNER)).unwrap();
    assert!(fixture.account(SPENT).exists());
    assert!(fixture.read(company).is_err());
    assert!(fixture.commit(company, &save).is_err());
    assert!(!fixture.account(OWNER).exists());
    println!(
        "KAREERO_PRIVATE_EXPERIENCE_CHECK private_experience_missing_or_substituted_witness_never_provisions"
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn private_experience_is_read_and_saved_after_the_disk_is_renumbered() {
    let fixture = Fixture::enroll(true);
    let company = Uuid::new_v4();
    let first = Change::save(None, "Synthetic note".into()).unwrap();
    assert!(matches!(
        fixture.commit(company, &first),
        Ok(CommitOutcome::Recorded(_))
    ));

    let _restarted = renumbered_disk::restart();
    let current = fixture.read(company).unwrap();
    assert_eq!(current.text.as_deref(), Some("Synthetic note"));
    let second = Change::save(current.revision, "Another synthetic note".into()).unwrap();
    assert!(matches!(
        fixture.commit(company, &second),
        Ok(CommitOutcome::Recorded(_))
    ));
    let text = fixture.read(company).unwrap().text;
    assert_eq!(text.as_deref(), Some("Another synthetic note"));

    // Ignoring the device number admits neither a copy nor a second name.
    for original in [
        fixture.account(OWNER),
        fixture.writing.join(MAIN),
        fixture.writing.join(JOURNAL),
    ] {
        let kept = original.with_extension("kept");
        std::fs::hard_link(&original, &kept).unwrap();
        assert!(fixture.read(company).is_err());
        std::fs::remove_file(&original).unwrap();
        std::fs::copy(&kept, &original).unwrap();
        assert!(fixture.read(company).is_err());
        assert!(fixture.commit(company, &second).is_err());
        std::fs::remove_file(&original).unwrap();
        std::fs::rename(&kept, &original).unwrap();
        assert!(fixture.read(company).is_ok());
    }
    println!(
        "KAREERO_PRIVATE_EXPERIENCE_CHECK private_experience_is_read_and_saved_after_the_disk_is_renumbered"
    );
}

/// Every file of the store, with its absence, for a comparison of every byte.
fn store_bytes(fixture: &Fixture) -> [Option<Vec<u8>>; 4] {
    [
        fixture.account(OWNER),
        fixture.account(SPENT),
        fixture.writing.join(MAIN),
        fixture.writing.join(JOURNAL),
    ]
    .map(|path| std::fs::read(path).ok())
}

impl Fixture {
    /// Open and read as the page does, and require that nothing was written.
    fn condition(&self) -> Option<Stopped> {
        let before = store_bytes(self);
        let read = self.read(Uuid::new_v4()).is_ok();
        let condition =
            with_protected_writing(&self.config, &self.profile, WritingAccess::Read, |owner| {
                stopped(owner)
            })
            .unwrap();
        assert!(before == store_bytes(self), "a read changed the store");
        assert!(
            read == condition.is_none(),
            "the state and the read disagree"
        );
        condition
    }

    fn set_up(&self) -> Result<(), Unconfirmed> {
        with_protected_writing(&self.config, &self.profile, WritingAccess::Write, |owner| {
            set_up_again(owner, &|| true)
        })
    }

    fn finish(&self) -> Result<(), Unconfirmed> {
        with_protected_writing(&self.config, &self.profile, WritingAccess::Write, |owner| {
            finish_save(owner, &|| true)
        })
    }

    /// A save alone refuses and writes nothing, the action completes the store,
    /// and then one save and one read work.
    fn complete_and_use(&self) {
        assert!(self.condition() == Some(Stopped::SetUpAgain));
        let before = store_bytes(self);
        let company = Uuid::new_v4();
        let typed = Change::save(None, "Words typed before the stop".into()).unwrap();
        assert!(self.commit(company, &typed).is_err());
        assert!(before == store_bytes(self), "a save alone wrote");
        self.set_up().unwrap();
        assert!(self.condition().is_none());
        assert_eq!(self.read(company).unwrap().revision, None);
        let after = store_bytes(self);
        self.set_up().unwrap();
        self.finish().unwrap();
        assert!(after == store_bytes(self), "a repeated action wrote");
        let note = Change::save(None, "Synthetic note".into()).unwrap();
        assert!(matches!(
            self.commit(company, &note),
            Ok(CommitOutcome::Recorded(_))
        ));
        assert!(note.confirms(&self.read(company).unwrap()));
        assert!(self.condition().is_none());
    }

    /// The record keeps its object and its unused line; the rest is removed.
    fn forget(&self, unused: &[u8]) {
        std::fs::OpenOptions::new()
            .write(true)
            .open(self.account(OWNER))
            .unwrap()
            .set_len(unused.len() as u64)
            .unwrap();
        assert!(std::fs::read(self.account(OWNER)).unwrap() == unused);
        for path in [
            self.account(SPENT),
            self.writing.join(MAIN),
            self.writing.join(JOURNAL),
        ] {
            match std::fs::remove_file(path) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                    panic!("the store could not be reset")
                }
                _ => {}
            }
        }
    }

    /// The lines which one first save wrote, from a store made unused again.
    fn first_save(&self, unused: &[u8]) -> Written {
        self.forget(unused);
        self.save_once();
        let record = std::fs::read(self.account(OWNER)).unwrap();
        let mut lines = record[unused.len()..].split_inclusive(|byte| *byte == b'\n');
        Written {
            marker: std::fs::read(self.account(SPENT)).unwrap(),
            reserved: lines.next().unwrap().to_vec(),
            complete: lines.next().unwrap().to_vec(),
        }
    }

    fn save_once(&self) {
        let note = Change::save(None, "Synthetic note".into()).unwrap();
        assert!(matches!(
            self.commit(Uuid::new_v4(), &note),
            Ok(CommitOutcome::Recorded(_))
        ));
    }
}

struct Written {
    marker: Vec<u8>,
    reserved: Vec<u8>,
    complete: Vec<u8>,
}

fn cut_to(path: &std::path::Path, length: usize) {
    std::fs::OpenOptions::new()
        .write(true)
        .open(path)
        .unwrap()
        .set_len(length as u64)
        .unwrap();
}

/// Places at which a written line may end: nothing, its first byte, inside the
/// device number of each object it adds, about halfway and just before its end.
fn cuts(line: &[u8], added: &[&str]) -> Vec<usize> {
    let mut cuts = vec![0, 1, line.len() / 2, line.len() - 1];
    for object in added {
        let key = format!("\"{object}\":{{\"device\":");
        let digits = line
            .windows(key.len())
            .position(|found| found == key.as_bytes())
            .unwrap()
            + key.len();
        cuts.extend([digits, digits + 1]);
    }
    cuts.sort_unstable();
    cuts.dedup();
    cuts
}

#[test]
#[ignore = "needs an isolated account"]
fn private_note_set_up_completes_every_stop_of_a_first_save() {
    let fixture = Fixture::enroll(true);
    let unused = std::fs::read(fixture.account(OWNER)).unwrap();
    assert!(fixture.condition().is_none());

    // A visit which ends during the first save, at each question it is asked.
    let mut shapes = std::collections::BTreeSet::new();
    for questions in 0.. {
        fixture.forget(&unused);
        let asked = std::cell::Cell::new(0);
        let note = Change::save(None, "Synthetic note".into()).unwrap();
        let company = Uuid::new_v4();
        let saved = with_protected_writing(
            &fixture.config,
            &fixture.profile,
            WritingAccess::Write,
            |owner| {
                commit(
                    owner,
                    company,
                    &|| {
                        asked.set(asked.get() + 1);
                        asked.get() <= questions
                    },
                    &note,
                )
            },
        );
        if saved.is_ok() {
            break;
        }
        assert!(questions < 2000, "the first save never finished");
        // Many questions fall between two writes: each shape is completed once.
        let shape = store_bytes(&fixture).map(|bytes| bytes.map(|bytes| bytes.len()));
        if !shapes.insert(shape) {
            continue;
        }
        let _restarted = renumbered_disk::restart();
        // The last questions follow the commit: that save is then complete.
        match fixture.condition() {
            Some(Stopped::SetUpAgain) => fixture.complete_and_use(),
            None => {}
            _ => panic!("a stopped first save was not offered set up"),
        }
    }
    assert!(shapes.len() > 5, "too few stops were reached");

    // Lines written in part, each made from a finished first save in place. A
    // new marker has other identifiers, so its lines are measured each time.
    for index in 0.. {
        let written = fixture.first_save(&unused);
        let cuts = cuts(&written.marker, &["marker"]);
        let cut = cuts.get(index).copied().unwrap_or(written.marker.len());
        cut_to(&fixture.account(OWNER), unused.len());
        cut_to(&fixture.account(SPENT), cut);
        std::fs::remove_file(fixture.writing.join(MAIN)).unwrap();
        std::fs::remove_file(fixture.writing.join(JOURNAL)).unwrap();
        let _restarted = renumbered_disk::restart();
        fixture.complete_and_use();
        if index >= cuts.len() {
            break;
        }
    }
    for index in 0.. {
        let written = fixture.first_save(&unused);
        let Some(cut) = cuts(&written.reserved, &["spent"]).get(index).copied() else {
            break;
        };
        cut_to(&fixture.account(OWNER), unused.len() + cut);
        std::fs::remove_file(fixture.writing.join(MAIN)).unwrap();
        std::fs::remove_file(fixture.writing.join(JOURNAL)).unwrap();
        let _restarted = renumbered_disk::restart();
        fixture.complete_and_use();
    }
    for index in 0.. {
        let written = fixture.first_save(&unused);
        let Some(cut) = cuts(&written.complete, &["main", "journal"])
            .get(index)
            .copied()
        else {
            break;
        };
        cut_to(
            &fixture.account(OWNER),
            unused.len() + written.reserved.len() + cut,
        );
        cut_to(&fixture.writing.join(MAIN), 0);
        cut_to(&fixture.writing.join(JOURNAL), 0);
        let _restarted = renumbered_disk::restart();
        fixture.complete_and_use();
    }

    // A reservation beside one or no file.
    for keep in [None, Some(MAIN), Some(JOURNAL)] {
        let written = fixture.first_save(&unused);
        cut_to(
            &fixture.account(OWNER),
            unused.len() + written.reserved.len(),
        );
        for leaf in [MAIN, JOURNAL] {
            if keep == Some(leaf) {
                cut_to(&fixture.writing.join(leaf), 0);
            } else {
                std::fs::remove_file(fixture.writing.join(leaf)).unwrap();
            }
        }
        fixture.complete_and_use();
    }

    // The action itself stops after each of its writes and is then repeated.
    for writes in 1.. {
        fixture.forget(&unused);
        fixture.save_once();
        cut_to(&fixture.account(OWNER), unused.len());
        cut_to(&fixture.account(SPENT), 1);
        std::fs::remove_file(fixture.writing.join(MAIN)).unwrap();
        std::fs::remove_file(fixture.writing.join(JOURNAL)).unwrap();
        stopped_first_save::interruption::after(writes);
        if fixture.set_up().is_ok() {
            stopped_first_save::interruption::after(usize::MAX);
            assert!(writes > 3, "too few writes were stopped");
            break;
        }
        assert!(writes < 20, "the action never finished");
        fixture.complete_and_use();
    }
    println!(
        "KAREERO_PRIVATE_EXPERIENCE_CHECK private_note_set_up_completes_every_stop_of_a_first_save"
    );
}

const STOPPED_NOTES: &str = "KAREERO_STOPPED_NOTE_DATABASE";
const STOPPED_NOTES_CUT: &str = "KAREERO_STOPPED_NOTE_CUT";
const STOPPED_NOTES_SIGNAL: &str = "KAREERO_STOPPED_NOTE_SIGNAL";
const STOPPED_NOTES_CHANGE: &str = "KAREERO_STOPPED_NOTE_CHANGE";

/// In the second process: begin the asked change and wait at the asked cut to
/// be killed. SQLite's own writes leave the same journal as the store's.
fn stop_a_note_database_when_asked() {
    let Some(database) = std::env::var_os(STOPPED_NOTES) else {
        return;
    };
    let database = std::path::Path::new(&database);
    let cut = std::env::var(STOPPED_NOTES_CUT).unwrap();
    let cut = ordinary_store::pause::Cut::BOTH
        .into_iter()
        .find(|found| found.name() == cut)
        .unwrap();
    ordinary_store::pause::arm(
        database.file_name().unwrap().to_str().unwrap(),
        cut,
        std::path::Path::new(&std::env::var_os(STOPPED_NOTES_SIGNAL).unwrap()),
    );
    let change = std::env::var(STOPPED_NOTES_CHANGE).unwrap();
    rusqlite::Connection::open(database)
        .unwrap()
        .execute_batch(&format!(
            "PRAGMA journal_mode=PERSIST; PRAGMA foreign_keys=OFF; BEGIN; {change}; COMMIT"
        ))
        .unwrap();
    panic!("the note change was not held");
}

fn kill_a_change(
    test: &str,
    database: &std::path::Path,
    cut: ordinary_store::pause::Cut,
    change: &str,
) {
    let selector = module_path!().split_once("::").unwrap().1;
    let signal = std::env::temp_dir().join(format!("note-save-{}", Uuid::new_v4()));
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            &format!("{selector}::{test}"),
            "--exact",
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(STOPPED_NOTES, database)
        .env(STOPPED_NOTES_CUT, cut.name())
        .env(STOPPED_NOTES_SIGNAL, &signal)
        .env(STOPPED_NOTES_CHANGE, change)
        // The hosted check reads one test's report; the child's must not join it.
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let held = (0..3000).any(|_| {
        std::thread::sleep(std::time::Duration::from_millis(10));
        signal.exists() || child.try_wait().unwrap().is_some()
    }) && signal.exists();
    child.kill().unwrap();
    child.wait().unwrap();
    assert!(held, "the note change was not held");
}

#[test]
#[ignore = "needs an isolated account"]
fn private_note_set_up_completes_a_stopped_first_transaction() {
    stop_a_note_database_when_asked();
    let fixture = Fixture::enroll(true);
    let test = "private_note_set_up_completes_a_stopped_first_transaction";
    let unused = std::fs::read(fixture.account(OWNER)).unwrap();
    let main = fixture.writing.join(MAIN);
    let journal = fixture.writing.join(JOURNAL);
    // A first transaction which the store itself rolled back.
    let roll_back = || {
        fixture.forget(&unused);
        with_protected_writing(
            &fixture.config,
            &fixture.profile,
            WritingAccess::Write,
            |owner| {
                prepare_store(owner, &EXPERIENCES, &|| true, |pair, custody| {
                    let committed = write_prepared_pair(pair.write()?, custody, |rows| {
                        let domain = custody.record.identity.private_experience.unwrap();
                        schema::initialize(rows, custody.record.owner, domain)?;
                        Err::<(), _>(PrivateStoreUnavailable)
                    });
                    assert!(matches!(committed, PreparedPairResult::RolledBack));
                    Ok(())
                })
            },
        )
        .unwrap();
    };
    roll_back();
    assert_eq!(std::fs::metadata(&main).unwrap().len(), 0);
    assert!(std::fs::metadata(&journal).unwrap().len() <= 512);
    fixture.complete_and_use();
    // One stopped between the cut of its journal and its tables.
    roll_back();
    stopped_first_save::interruption::after(1);
    assert!(fixture.set_up().is_err());
    assert_eq!(std::fs::metadata(&journal).unwrap().len(), 0);
    fixture.complete_and_use();

    // A first transaction which a killed process left, before and after its
    // pages reached the database.
    for cut in ordinary_store::pause::Cut::BOTH {
        fixture.forget(&unused);
        fixture.save_once();
        cut_to(&main, 0);
        cut_to(&journal, 0);
        kill_a_change(test, &main, cut, "CREATE TABLE stopped (value)");
        let pages = std::fs::metadata(&main).unwrap().len() > 0;
        assert!(pages == (cut == ordinary_store::pause::Cut::Pages));
        let _restarted = renumbered_disk::restart();
        fixture.complete_and_use();
    }

    // The action stops after rolling such a database back.
    fixture.forget(&unused);
    fixture.save_once();
    cut_to(&main, 0);
    cut_to(&journal, 0);
    kill_a_change(
        test,
        &main,
        ordinary_store::pause::Cut::Pages,
        "CREATE TABLE stopped (value)",
    );
    stopped_first_save::interruption::after(1);
    assert!(fixture.set_up().is_err());
    assert_eq!(std::fs::metadata(&main).unwrap().len(), 0);
    fixture.complete_and_use();
    println!(
        "KAREERO_PRIVATE_EXPERIENCE_CHECK private_note_set_up_completes_a_stopped_first_transaction"
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn a_stopped_later_note_save_is_finished_only_by_the_person() {
    stop_a_note_database_when_asked();
    let fixture = Fixture::enroll(true);
    let test = "a_stopped_later_note_save_is_finished_only_by_the_person";
    let company = Uuid::new_v4();
    let note = Change::save(None, "Synthetic note".into()).unwrap();
    assert!(matches!(
        fixture.commit(company, &note),
        Ok(CommitOutcome::Recorded(_))
    ));
    let main = fixture.writing.join(MAIN);
    let saved = std::fs::read(&main).unwrap();
    for cut in ordinary_store::pause::Cut::BOTH {
        kill_a_change(test, &main, cut, "DROP TABLE private_experience_current");
        let _restarted = renumbered_disk::restart();
        // No start ran here, as when a start could not recover the store.
        assert!(fixture.condition() == Some(Stopped::FinishSave));
        let before = store_bytes(&fixture);
        assert!(fixture.set_up().is_err());
        assert!(
            before == store_bytes(&fixture),
            "set up changed a later save"
        );
        fixture.finish().unwrap();
        assert!(fixture.condition().is_none());
        assert!(
            std::fs::read(&main).unwrap() == saved,
            "the notes are not as they were"
        );
        assert!(note.confirms(&fixture.read(company).unwrap()));
        let after = store_bytes(&fixture);
        fixture.finish().unwrap();
        assert!(after == store_bytes(&fixture), "a repeated finish wrote");
    }
    println!(
        "KAREERO_PRIVATE_EXPERIENCE_CHECK a_stopped_later_note_save_is_finished_only_by_the_person"
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn private_note_set_up_is_never_offered_for_a_store_it_cannot_prove() {
    let fixture = Fixture::enroll(true);
    let unused = std::fs::read(fixture.account(OWNER)).unwrap();
    let main = fixture.writing.join(MAIN);
    let journal = fixture.writing.join(JOURNAL);
    let record = fixture.account(OWNER);
    let company = Uuid::new_v4();
    let note = Change::save(None, "Synthetic note".into()).unwrap();
    assert!(matches!(
        fixture.commit(company, &note),
        Ok(CommitOutcome::Recorded(_))
    ));

    // One committed note and no active journal.
    let complete = store_bytes(&fixture);
    assert!(fixture.condition().is_none());
    fixture.set_up().unwrap();
    fixture.finish().unwrap();
    assert!(
        complete == store_bytes(&fixture),
        "a complete store changed"
    );

    // A passing failure to open a file says nothing about the store.
    stopped_first_save::passing_failure::refuse_the_next_opening();
    let unread = with_protected_writing(
        &fixture.config,
        &fixture.profile,
        WritingAccess::Read,
        |owner| stopped(owner),
    );
    assert!(unread.is_err());
    assert!(!stopped_first_save::passing_failure::waiting());
    assert!(
        complete == store_bytes(&fixture),
        "a failed reading changed the store"
    );
    assert!(fixture.condition().is_none());

    let refused = |state: Stopped| {
        assert!(fixture.condition() == Some(state));
        let before = store_bytes(&fixture);
        assert!(fixture.set_up().is_err());
        assert!(fixture.finish().is_err());
        assert!(before == store_bytes(&fixture), "a refused store changed");
    };
    let kept = |path: &std::path::Path| path.with_extension("kept");
    // A missing, a replaced and a linked file.
    for path in [&main, &journal, &record, &fixture.account(SPENT)] {
        std::fs::rename(path, kept(path)).unwrap();
        refused(Stopped::CannotUse);
        std::fs::copy(kept(path), path).unwrap();
        refused(Stopped::CannotUse);
        std::fs::remove_file(path).unwrap();
        std::fs::rename(kept(path), path).unwrap();
        std::fs::hard_link(path, kept(path)).unwrap();
        refused(Stopped::CannotUse);
        std::fs::remove_file(kept(path)).unwrap();
        assert!(fixture.condition().is_none());
    }

    // Another profile's record, in the same file.
    let line = String::from_utf8(std::fs::read(&record).unwrap()).unwrap();
    let applicant = with_protected_writing(
        &fixture.config,
        &fixture.profile,
        WritingAccess::Read,
        |owner| Ok(owner.receipt.applicant_id.to_string()),
    )
    .unwrap();
    assert!(line.contains(&applicant));
    std::fs::write(
        &record,
        line.replace(&applicant, &Uuid::new_v4().to_string()),
    )
    .unwrap();
    refused(Stopped::CannotUse);
    std::fs::write(&record, &line).unwrap();

    // A database emptied in place after a second save keeps every journal byte.
    let second = Change::save(Some(note.revision()), "Another synthetic note".into()).unwrap();
    assert!(matches!(
        fixture.commit(company, &second),
        Ok(CommitOutcome::Recorded(_))
    ));
    assert!(std::fs::metadata(&journal).unwrap().len() > 512);
    cut_to(&main, 0);
    refused(Stopped::CannotUse);

    // Shapes which no stop leaves.
    fixture.forget(&unused);
    std::fs::write(&record, &unused[..unused.len() / 2]).unwrap();
    refused(Stopped::CannotUse);
    std::fs::write(&record, &unused).unwrap();
    let written = fixture.first_save(&unused);
    cut_to(&record, unused.len() + written.reserved.len());
    refused(Stopped::CannotUse);
    cut_to(&record, unused.len());
    refused(Stopped::CannotUse);

    // Only when all four are absent has the profile no storage.
    fixture.forget(&unused);
    std::fs::rename(&record, kept(&record)).unwrap();
    refused(Stopped::NoStorage);
    assert!(!record.exists());
    println!(
        "KAREERO_PRIVATE_EXPERIENCE_CHECK private_note_set_up_is_never_offered_for_a_store_it_cannot_prove"
    );
}
