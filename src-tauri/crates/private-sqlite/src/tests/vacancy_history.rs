//! A single already-saved row, unrelated to any active workspace.
use super::*;
use VacancyReadPhase as Phase;
use uuid::Uuid;

const LEAF: &str = "goal-vacancies.sqlite3";
const SCHEMA: CampaignVacancySchema = CampaignVacancySchema {
    application_id: 0x4b565343,
    table: "CREATE TABLE vacancies(goal_id TEXT,provider TEXT,listing_id TEXT,vacancy_id TEXT UNIQUE,checked_ns INTEGER,record TEXT,PRIMARY KEY(goal_id,provider,listing_id)) STRICT",
    index: "CREATE INDEX goal_vacancies_by_check ON vacancies(goal_id,checked_ns DESC,vacancy_id)",
    assessments: "CREATE TABLE vacancy_assessments(id INTEGER PRIMARY KEY) STRICT",
    browser: "CREATE TABLE browser_assessments(id INTEGER PRIMARY KEY) STRICT",
};

struct Original {
    profile: TempDir,
    goal: Uuid,
    listing: String,
    vacancy: String,
}

impl Original {
    fn new(version: u32, length: usize) -> Self {
        let subject = Self {
            profile: tempdir().unwrap(),
            goal: Uuid::new_v4(),
            listing: "b".repeat(64),
            vacancy: "a".repeat(64),
        };
        fs::set_permissions(subject.profile.path(), fs::Permissions::from_mode(0o700)).unwrap();
        let path = subject.profile.path().join(LEAF);
        let db = Connection::open(&path).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
        db.pragma_update(None, "application_id", SCHEMA.application_id)
            .unwrap();
        db.pragma_update(None, "user_version", version).unwrap();
        db.execute(SCHEMA.table, []).unwrap();
        db.execute(SCHEMA.index, []).unwrap();
        if version >= 2 {
            db.execute(SCHEMA.assessments, []).unwrap();
        }
        if version >= 3 {
            db.execute(SCHEMA.browser, []).unwrap();
        }
        db.execute(
            "INSERT INTO vacancies VALUES(?1,'official_campaign',?2,?3,42,?4)",
            rusqlite::params![
                subject.goal.to_string(),
                subject.listing,
                subject.vacancy,
                "a".repeat(length)
            ],
        )
        .unwrap();
        db.close().unwrap();
        subject
    }

    fn read(
        &self,
        current: impl Fn(Phase) -> bool,
        publish: impl FnOnce(
            CampaignVacancyRecord,
            &dyn Fn() -> Result<(), PrivateStoreUnavailable>,
        ) -> Result<(), PrivateStoreUnavailable>,
    ) -> Result<(), PrivateStoreUnavailable> {
        let profile = self.profile.path();
        let dir = metadata_handle(profile);
        let main = metadata_handle(&profile.join(LEAF));
        let source = CampaignVacancyRead {
            profile,
            directory: dir.as_fd(),
            main: main.as_fd(),
            goal: self.goal,
            listing: &self.listing,
            vacancy: &self.vacancy,
            schema: SCHEMA,
        };
        read_original_campaign_vacancy(source, current, publish)
    }
}

#[test]
fn selected_vacancy_retains_the_original_until_successful_close() {
    let subject = Original::new(1, 10);
    let path = subject.profile.path().join(LEAF);
    let before = fs::read(&path).unwrap();
    for stop in [
        Some(Phase::Reading),
        Some(Phase::BeforeClose),
        Some(Phase::AfterClose),
        None,
    ] {
        let staged = Cell::new(false);
        let closing = Cell::new(false);
        let closed = Cell::new(false);
        let outcome = subject.read(
            |phase| {
                match phase {
                    Phase::BeforeClose => {
                        assert!(staged.get());
                        closing.set(true);
                    }
                    Phase::AfterClose => {
                        assert!(closing.get());
                        closed.set(true);
                    }
                    Phase::Reading => (),
                }
                Some(phase) != stop
            },
            |row, live| {
                live()?;
                assert_eq!(row.checked_ns, 42);
                assert_eq!(row.record, "a".repeat(10));
                staged.set(true);
                live()
            },
        );
        assert_eq!(outcome.is_ok(), stop.is_none());
        assert_eq!(staged.get(), stop != Some(Phase::Reading));
        assert_eq!(closing.get(), staged.get());
        assert_eq!(
            closed.get(),
            stop.is_none() || stop == Some(Phase::AfterClose)
        );
        assert_eq!(fs::read(&path).unwrap(), before);
    }
}

#[test]
fn the_vacancy_reader_requires_its_exact_goal_listing_and_version() {
    let mut subject = Original::new(1, 10);
    let refused = |s: &Original| assert!(s.read(|_| true, |_, _| panic!("wrong vacancy")).is_err());
    let goal = subject.goal;
    subject.goal = Uuid::new_v4();
    refused(&subject);
    subject.goal = goal;
    std::mem::swap(&mut subject.vacancy, &mut subject.listing);
    refused(&subject);
    std::mem::swap(&mut subject.vacancy, &mut subject.listing);
    subject.listing = "c".repeat(64);
    refused(&subject);
    subject.listing = "b".repeat(64);
    subject.vacancy = "c".repeat(64);
    refused(&subject);
    refused(&Original::new(4, 10));
    refused(&Original::new(1, 0));
    refused(&Original::new(1, 262_145));
    for version in [1, 2, 3] {
        Original::new(version, 262_144)
            .read(
                |_| true,
                |row, live| {
                    assert_eq!(row.record.len(), 262_144);
                    live()
                },
            )
            .unwrap();
    }
}

#[test]
fn disputed_vacancy_remains_held_even_if_the_owner_returns() {
    let subject = Original::new(2, 20);
    let valid = Cell::new(true);
    let staged = Cell::new(false);
    let outcome = subject.read(
        |_| valid.get(),
        |_, live| {
            live()?;
            staged.set(true);
            valid.set(false);
            assert!(live().is_err());
            valid.set(true);
            assert!(live().is_err());
            Ok(())
        },
    );
    assert!(staged.get() && outcome.is_err());
    subject.read(|_| true, |_, live| live()).unwrap();
}
