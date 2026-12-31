use super::*;
use crate::saved_goal_entries::{with_fixture_report_form, with_fixture_selected_posting};
use private_sqlite::PrivateStore;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs::{self, OpenOptions},
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::PathBuf,
};

struct FixtureNamespace {
    profile: PathBuf,
    workspace: File,
    child_name: String,
    child: File,
    selected: ApplicantSelection,
    active: bool,
}
impl FixtureNamespace {
    fn new(profile: &Path, name: &str, selected: ApplicantSelection) -> Self {
        Self {
            profile: profile.into(),
            workspace: File::open(profile).unwrap(),
            child_name: name.into(),
            child: File::open(profile.join(name)).unwrap(),
            selected,
            active: true,
        }
    }
    fn create_pair(&self) {
        for name in [FILE.to_owned(), format!("{FILE}-journal")] {
            OpenOptions::new()
                .create_new(true)
                .write(true)
                .mode(0o600)
                .open(self.profile.join(&self.child_name).join(name))
                .unwrap()
                .sync_all()
                .unwrap();
        }
        self.child.sync_all().unwrap();
    }
    fn files(&self, write: bool) -> (File, File) {
        let dir = self.profile.join(&self.child_name);
        let main = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_PATH | libc::O_NOFOLLOW)
            .open(dir.join(FILE))
            .unwrap();
        let journal = OpenOptions::new()
            .read(true)
            .write(write)
            .custom_flags(libc::O_NOFOLLOW)
            .open(dir.join(format!("{FILE}-journal")))
            .unwrap();
        (main, journal)
    }
    fn pair<'a>(&'a self, files: &'a (File, File)) -> PreparedPair<'a> {
        PreparedPair {
            main: PrivateStore {
                root_path: &self.profile,
                root: self.workspace.as_fd(),
                directory_name: &self.child_name,
                directory: self.child.as_fd(),
                leaf_name: FILE,
                leaf: files.0.as_fd(),
            },
            journal: files.1.as_fd(),
        }
    }
}
impl PreparedPairCustody for FixtureNamespace {
    fn originals_current(&self, _: PreparedPairUse) -> bool {
        self.active
            && self
                .profile
                .join(&self.child_name)
                .metadata()
                .is_ok_and(|named| {
                    self.child.metadata().is_ok_and(|original| {
                        named.dev() == original.dev() && named.ino() == original.ino()
                    })
                })
    }
}
impl ReportWritingNamespace for FixtureNamespace {
    fn selection(&self) -> ApplicantSelection {
        self.selected
    }
    fn original_profile(&self) -> &File {
        &self.workspace
    }
    fn original_workspace(&self) -> &File {
        &self.workspace
    }
    fn committed_writing_directory(&self) -> &File {
        &self.child
    }
    fn originals_current_with(&self, at: PreparedPairUse, own: &dyn Fn() -> bool) -> bool {
        self.originals_current(at) && own()
    }
    fn admit_content_writes_with(&self, own: &dyn Fn() -> bool) -> bool {
        self.originals_current_with(PreparedPairUse::OriginalObjects, own)
            && self.admit_content_writes()
            && self.originals_current_with(PreparedPairUse::OriginalObjects, own)
    }
}

impl OriginalReportForm {
    fn claim_fixture_request(
        &self,
        held: &HeldSavedGoal<'_>,
        posting: &OwnedPosting,
        custody: &impl ReportWritingNamespace,
        pair: &PreparedPair<'_>,
        request: &ReportRequest,
    ) -> Result<ReportAdmission, PrivateStoreUnavailable> {
        self.validate_save(held, posting, request)?;
        self.claim(held, posting, custody, pair, request)
    }
}

fn populate_existing_report(
    rows: &PreparedRows<'_>,
    selection: &ReportSelection,
    report: Uuid,
    request: Uuid,
) -> Result<(), PrivateStoreUnavailable> {
    rows.execute("INSERT INTO applicant_reports(report,original_request,origin,goal,campaign,assessment,occurrence,
        official_authority,official_tenant,official_posting) VALUES(?1,?2,'applicant_reported',?3,?4,?5,?6,?7,?8,?9)",
        params![report.as_bytes(),request.as_bytes(),selection.goal.as_bytes(),selection.campaign.as_bytes(),selection.assessment.as_bytes(),
            selection.occurrence,selection.authority,selection.tenant,selection.posting_id])?;
    rows.execute(
        "INSERT INTO report_revisions VALUES(?1,1,NULL,?2,'recorded','email','2028-02-29',100)",
        params![report.as_bytes(), request.as_bytes()],
    )?;
    rows.execute("INSERT INTO report_operations VALUES(?1,?2,'recorded',?3,?4,?5,'committed_original',?6,1,NULL)",
        params![request.as_bytes(),Uuid::new_v4().as_bytes(),selection.goal.as_bytes(),selection.occurrence,
            selection.frozen_intent(request, "recorded", None, Some((&ReportedChannel::Email, Some("2028-02-29"))))?,report.as_bytes()])?;
    Ok(())
}

fn file_bytes(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    fs::read_dir(dir)
        .unwrap()
        .filter_map(|member| {
            let path = member.unwrap().path();
            path.is_file().then(|| {
                (
                    path.file_name().unwrap().to_str().unwrap().to_owned(),
                    fs::read(path).unwrap(),
                )
            })
        })
        .collect()
}

fn stage_existing_import(profile: &Path) -> (String, Value) {
    use crate::{
        career_documents::{DocumentStore, inspect_history_document},
        career_history::inspect_history,
        goal_agent::history,
    };
    let raw =
        br#"{"version":1,"rows":[{"source":"greenhouse","posting":"legacy-77","kind":"application","status":"sent"}]}"#;
    let imported = inspect_history_document(
        "previous-applications.json",
        &inspect_history(raw.to_vec()).unwrap(),
    )
    .unwrap();
    let meta = imported.metadata();
    let stored = DocumentStore::new(profile)
        .import(
            &imported,
            &meta.token,
            &meta.content_digest,
            "history",
            None,
            &Uuid::new_v4().to_string(),
        )
        .unwrap();
    let mapping = json!({
        "sourceAuthority": "source",
        "postingId": "posting",
        "advertisedUrl": null,
        "destination": null,
        "channel": null,
        "date": null,
        "outcome": "status",
        "recordKind": "kind",
        "applicationValues": ["application"],
        "reportedValues": ["sent"],
        "uncertainValues": ["waiting"]
    });
    let review_input = json!({
        "version": 1,
        "fileVersionId": stored.file_version_id,
        "contentDigest": stored.content_digest,
        "mapping": mapping
    });
    let review =
        history::review(profile, serde_json::from_value(review_input).unwrap(), 100).unwrap();
    assert_eq!(review["batch"]["rows"][0]["recordKind"], "application");
    let op = Uuid::new_v4().to_string();
    let confirmation = json!({
        "version": 1,
        "operationId": op,
        "previewToken": review["previewToken"],
        "fileVersionId": stored.file_version_id,
        "contentDigest": stored.content_digest,
        "mappingDigest": review["batch"]["mappingDigest"],
        "mapping": mapping,
        "acceptedRowIds": [review["batch"]["rows"][0]["rowId"]]
    });
    let receipt =
        history::confirm(profile, serde_json::from_value(confirmation).unwrap(), 101).unwrap();
    assert_eq!(receipt["status"], "staged");
    assert_eq!(receipt["accepted"], 1);
    let checked = history::check(
        profile,
        serde_json::from_value(json!({"version":1,"operationId":op})).unwrap(),
    )
    .unwrap();
    (op, checked)
}

#[test]
#[ignore = "requires original existing Campaign and uncertain-attempt fixture"]
fn original_report_pair_reads_absent_empty_and_existing_history_without_changing_original_application_records()
 {
    let source = PathBuf::from(std::env::var_os("KAREERO_PRIOR_APPLICATION_FIXTURE").unwrap());
    let saved: Value =
        serde_json::from_slice(&fs::read(source.join("saved-official-occurrences.json")).unwrap())
            .unwrap();
    let temp = tempfile::tempdir().unwrap();
    let profile = temp.path().join("app-profile");
    fs::create_dir(&profile).unwrap();
    fs::set_permissions(&profile, fs::Permissions::from_mode(0o700)).unwrap();
    let originals = file_bytes(&source.join("app-profile"));
    for name in originals.keys() {
        fs::copy(source.join("app-profile").join(name), profile.join(name)).unwrap();
    }
    let goal = saved["first"]["goal"].as_str().unwrap();
    let mail = crate::goal_agent::tests::saved_mail_applications(&profile, goal);
    assert_eq!(mail[0]["status"], "uncertain");
    assert!(mail[0]["receipt"].is_null());
    let (import_request, imported) = stage_existing_import(&profile);
    let baseline = file_bytes(&profile);
    let directory = format!("applicant-writing-{}", Uuid::new_v4().simple());
    fs::create_dir(profile.join(&directory)).unwrap();
    fs::set_permissions(profile.join(&directory), fs::Permissions::from_mode(0o700)).unwrap();
    let report = Uuid::new_v4();
    let request = Uuid::new_v4();
    with_fixture_selected_posting(&profile, &saved["first"], 0, |held, posting| {
        let mut custody = FixtureNamespace::new(&profile, &directory, held.applicant);
        assert!(
            read_existing(None, &custody, held, posting, None)
                .unwrap()
                .reports
                .is_empty()
        );
        assert_eq!(fs::read_dir(profile.join(&directory)).unwrap().count(), 0);
        custody.create_pair();
        assert!(read_existing(None, &custody, held, posting, None).is_err());
        let pair = custody.files(true);
        assert!(
            read_existing(
                Some(custody.pair(&custody.files(false))),
                &custody,
                held,
                posting,
                None
            )
            .is_err()
        );
        assert_eq!(
            initialize_original(custody.pair(&pair), &custody, held, posting),
            PreparedPairResult::CommittedCandidate(())
        );
        assert!(
            read_existing(
                Some(custody.pair(&custody.files(false))),
                &custody,
                held,
                posting,
                None
            )
            .unwrap()
            .reports
            .is_empty()
        );
        let selection = ReportSelection::from_entry(held, posting).unwrap();
        assert_eq!(
            write_prepared_pair(custody.pair(&pair), &custody, |rows| {
                populate_existing_report(rows, &selection, report, request)
            }),
            PreparedPairResult::CommittedCandidate(())
        );
        custody.active = false;
        assert!(
            read_existing(
                Some(custody.pair(&custody.files(false))),
                &custody,
                held,
                posting,
                None
            )
            .is_err()
        );
    });
    let stable = file_bytes(&profile.join(&directory));
    for which in [1, 0] {
        with_fixture_selected_posting(&profile, &saved["first"], which, |held, posting| {
            let custody = FixtureNamespace::new(&profile, &directory, held.applicant);
            let files = custody.files(false);
            let page =
                read_existing(Some(custody.pair(&files)), &custody, held, posting, None).unwrap();
            assert!(page.continuation.is_none());
            if which == 1 {
                assert!(page.reports.is_empty());
            } else {
                let [prior] = page.reports.as_slice() else {
                    panic!("expected one original report")
                };
                assert_eq!(
                    (
                        prior.report_id,
                        prior.revision,
                        prior.saved_at,
                        prior.changed_at
                    ),
                    (report, 1, 100, 100)
                );
                assert_eq!(prior.channel, ReportedChannel::Email);
                assert_eq!(prior.application_date.as_deref(), Some("2028-02-29"));
                assert!(!prior.withdrawn);
            }
        });
    }
    let unsupported_name = format!("applicant-writing-{}", Uuid::new_v4().simple());
    fs::create_dir(profile.join(&unsupported_name)).unwrap();
    fs::set_permissions(
        profile.join(&unsupported_name),
        fs::Permissions::from_mode(0o700),
    )
    .unwrap();
    with_fixture_selected_posting(&profile, &saved["first"], 0, |held, posting| {
        let custody = FixtureNamespace::new(&profile, &unsupported_name, held.applicant);
        custody.create_pair();
        let files = custody.files(true);
        assert_eq!(
            write_prepared_pair(custody.pair(&files), &custody, |rows| {
                rows.execute(
                    "CREATE TABLE other_format (id INTEGER PRIMARY KEY) STRICT",
                    [],
                )?;
                Ok(())
            }),
            PreparedPairResult::CommittedCandidate(())
        );
        let unchanged = file_bytes(&profile.join(&unsupported_name));
        assert!(
            read_existing(
                Some(custody.pair(&custody.files(false))),
                &custody,
                held,
                posting,
                None
            )
            .is_err()
        );
        assert_eq!(
            initialize_original(custody.pair(&files), &custody, held, posting),
            PreparedPairResult::CheckOriginal
        );
        assert_eq!(file_bytes(&profile.join(&unsupported_name)), unchanged);
    });
    assert_eq!(file_bytes(&profile.join(&directory)), stable);
    assert_eq!(file_bytes(&profile), baseline);
    assert_eq!(
        crate::goal_agent::tests::saved_mail_applications(&profile, goal),
        mail
    );
    assert_eq!(
        crate::goal_agent::history::check(
            &profile,
            serde_json::from_value(json!({"version":1,"operationId":import_request})).unwrap()
        )
        .unwrap(),
        imported
    );
}

#[test]
#[ignore = "requires the original namesake Campaign, packet and uncertain mail attempt fixture"]
fn deliberate_reports_preserve_original_requests_dates_and_each_namesake_after_campaign_expiry() {
    let source = PathBuf::from(std::env::var_os("KAREERO_PRIOR_APPLICATION_FIXTURE").unwrap());
    let saved: Value =
        serde_json::from_slice(&fs::read(source.join("saved-official-occurrences.json")).unwrap())
            .unwrap();
    let scratch = tempfile::tempdir().unwrap();
    let profile = scratch.path().join("app-profile");
    fs::create_dir(&profile).unwrap();
    fs::set_permissions(&profile, fs::Permissions::from_mode(0o700)).unwrap();
    for name in file_bytes(&source.join("app-profile")).keys() {
        fs::copy(source.join("app-profile").join(name), profile.join(name)).unwrap();
    }
    let campaign = &saved["first"]["campaign"];
    let database = rusqlite::Connection::open(profile.join("campaigns.sqlite3")).unwrap();
    let wire: String = database
        .query_row(
            "SELECT plan FROM campaigns WHERE id=?1",
            [campaign.as_str().unwrap()],
            |row| row.get(0),
        )
        .unwrap();
    let mut plan: Value = serde_json::from_str(&wire).unwrap();
    plan["expiresAt"] = json!(1);
    assert_eq!(
        database
            .execute(
                "UPDATE campaigns SET plan=?1 WHERE id=?2",
                [plan.to_string(), campaign.as_str().unwrap().to_string()]
            )
            .unwrap(),
        1
    );
    drop(database);
    let goal = saved["first"]["goal"].as_str().unwrap();
    let original_attempt = crate::goal_agent::tests::saved_mail_applications(&profile, goal);
    let sealed: Value =
        serde_json::from_slice(&fs::read(source.join("terminal.json")).unwrap()).unwrap();
    assert_eq!(original_attempt, json!([sealed]));
    assert_eq!(original_attempt[0]["status"], "uncertain");
    assert!(original_attempt[0]["receipt"].is_null());
    let (import_request, imported) = stage_existing_import(&profile);
    let baseline = file_bytes(&profile);
    let directory = format!("applicant-writing-{}", Uuid::new_v4().simple());
    fs::create_dir(profile.join(&directory)).unwrap();
    fs::set_permissions(profile.join(&directory), fs::Permissions::from_mode(0o700)).unwrap();

    let mut originals = Vec::new();
    for (row, channel, date) in [
        (0, ReportedChannel::Email, Some("2028-02-29")),
        (1, ReportedChannel::Unknown, None),
    ] {
        let record = with_fixture_report_form(
            &profile,
            &saved["first"],
            row,
            |held, posting, form, active| {
                let namespace = FixtureNamespace::new(&profile, &directory, held.applicant);
                let before_offer = file_bytes(&profile.join(&directory));
                let id = form.offer(held, posting).unwrap();
                assert_eq!(form.offer(held, posting).unwrap(), id);
                assert_eq!(file_bytes(&profile.join(&directory)), before_offer);
                if row == 0 {
                    namespace.create_pair();
                }
                let read = namespace.files(false);
                let write = namespace.files(true);
                if row == 0 {
                    assert_eq!(
                        initialize_original(namespace.pair(&write), &namespace, held, posting),
                        PreparedPairResult::CommittedCandidate(()),
                    );
                }
                if row == 1 {
                    let unrelated =
                        read_existing(Some(namespace.pair(&read)), &namespace, held, posting, None)
                            .unwrap();
                    assert!(unrelated.reports.is_empty());
                }
                let request: ReportRequest = serde_json::from_value(
                    json!({"requestId":id, "reportedChannel":channel, "applicationDate":date}),
                )
                .unwrap();
                let claim = |value: &ReportRequest| {
                    form.claim_fixture_request(
                        held,
                        posting,
                        &namespace,
                        &namespace.pair(&read),
                        value,
                    )
                };
                let mut wrong = json!(request);
                wrong["requestId"] = json!(Uuid::new_v4());
                assert!(claim(&serde_json::from_value(wrong).unwrap()).is_err());
                let mut invalid = json!(request);
                invalid["applicationDate"] = json!("2027-02-29");
                assert!(claim(&serde_json::from_value(invalid).unwrap()).is_err());
                let ReportAdmission::First(save) = claim(&request).unwrap() else {
                    panic!("expected first claim");
                };
                assert!(matches!(claim(&request), Ok(ReportAdmission::ReadOriginal)));
                assert!(matches!(
                    read_recorded_original(
                        namespace.pair(&read),
                        &namespace,
                        held,
                        posting,
                        &request
                    ),
                    ReportResult::Unconfirmed
                ));
                let check_retained_request = || {
                    recover_recorded_original(namespace.pair(&read), &namespace, held, posting, id)
                };
                assert!(matches!(
                    check_retained_request(),
                    ReportResult::Unconfirmed
                ));
                let mut changed = json!(request);
                changed["applicationDate"] = json!("2028-03-01");
                assert!(claim(&serde_json::from_value(changed).unwrap()).is_err());
                let current = |_| active.load(std::sync::atomic::Ordering::Acquire);
                let settlement = ReportSettlementLease::hold(held, posting, &current).unwrap();
                let retained = save
                    .retain(&namespace, &settlement, namespace.pair(&write))
                    .ok()
                    .expect("the original Save admission should persist");
                let previous =
                    read_previous_report_saves(namespace.pair(&read), &namespace, held, posting)
                        .expect(
                            "the retained original should be addressable before the first report",
                        );
                let pending = json!(previous);
                assert_eq!(pending.as_array().unwrap().len(), 1);
                assert_eq!(pending[0]["requestId"], json!(id));
                assert_eq!(pending[0]["state"], "unconfirmed");
                assert_eq!(pending[0]["reportedChannel"], channel.stored());
                assert_eq!(pending[0]["applicationDate"], json!(date));
                assert!(pending[0]["receipt"].is_null());
                let result = serde_json::to_value(retained.record(
                    &namespace,
                    &settlement,
                    namespace.pair(&write),
                    namespace.pair(&read),
                ))
                .unwrap();
                assert_eq!(result["kind"], "committed_original", "{result}");
                assert_eq!(result["requestId"], json!(request)["requestId"]);
                assert_eq!(json!(check_retained_request()), result);
                assert_eq!(
                    result["posting"]["sourceUrl"],
                    saved["first"]["occurrences"][row]["sourceUrl"]
                );
                let report = &result["report"];
                assert_eq!(report["origin"], "applicant_reported");
                assert_eq!(report["reportedChannel"], channel.stored());
                assert_eq!(report["applicationDate"], json!(date));
                assert_eq!(report["revision"], 1);
                let at = time::OffsetDateTime::parse(
                    report["savedAt"].as_str().unwrap(),
                    &time::format_description::well_known::Rfc3339,
                )
                .unwrap();
                assert!(at.unix_timestamp() > 0);
                let page =
                    read_existing(Some(namespace.pair(&read)), &namespace, held, posting, None)
                        .unwrap();
                assert!(page.continuation.is_none());
                assert_eq!(json!(page.reports), json!([report]));
                assert_eq!(json!(page.posting), result["posting"]);
                assert_eq!(form.offer(held, posting).unwrap(), id);
                assert!(matches!(claim(&request), Ok(ReportAdmission::ReadOriginal)));
                (request, result)
            },
        )
        .unwrap();
        originals.push(record);
    }
    assert_ne!(
        originals[0].1["report"]["reportId"],
        originals[1].1["report"]["reportId"]
    );
    assert_ne!(originals[0].1["requestId"], originals[1].1["requestId"]);
    let stored = file_bytes(&profile.join(&directory));
    let stale = with_fixture_report_form(&profile, &saved["first"], 0, |held, posting, form, _| {
        let namespace = FixtureNamespace::new(&profile, &directory, held.applicant);
        let id = form.offer(held, posting).unwrap();
        let request = serde_json::from_value(
            json!({"requestId":id,"reportedChannel":"other","applicationDate":null}),
        )
        .unwrap();
        let ReportAdmission::First(save) = form
            .claim_fixture_request(
                held,
                posting,
                &namespace,
                &namespace.pair(&namespace.files(false)),
                &request,
            )
            .unwrap()
        else {
            panic!("expected first claim");
        };
        save
    })
    .unwrap();
    with_fixture_report_form(&profile, &saved["first"], 0, |held, posting, _, active| {
        let namespace = FixtureNamespace::new(&profile, &directory, held.applicant);
        let current = |_| active.load(std::sync::atomic::Ordering::Acquire);
        let guard = ReportSettlementLease::hold(held, posting, &current).unwrap();
        assert!(matches!(
            stale.record(
                &namespace,
                &guard,
                namespace.pair(&namespace.files(true)),
                namespace.pair(&namespace.files(false))
            ),
            ReportResult::Unavailable
        ));
    })
    .unwrap();
    with_fixture_report_form(
        &profile,
        &saved["first"],
        0,
        |held, posting, form, active| {
            let namespace = FixtureNamespace::new(&profile, &directory, held.applicant);
            let read = namespace.files(false);
            let write = namespace.files(true);
            let offered = form.offer(held, posting).unwrap();
            let request = serde_json::from_value(
                json!({"requestId":offered,"reportedChannel":"email","applicationDate":null}),
            )
            .unwrap();
            let ReportAdmission::First(save) = form
                .claim_fixture_request(held, posting, &namespace, &namespace.pair(&read), &request)
                .unwrap()
            else {
                panic!("expected first claim");
            };
            let foreign = tempfile::tempfile().unwrap();
            let mut crossed = namespace.pair(&write);
            crossed.journal = foreign.as_fd();
            let live = |_| active.load(std::sync::atomic::Ordering::Acquire);
            let guard = ReportSettlementLease::hold(held, posting, &live).unwrap();
            assert!(matches!(
                save.record(&namespace, &guard, crossed, namespace.pair(&read)),
                ReportResult::Unavailable
            ));
            assert!(matches!(
                form.claim_fixture_request(
                    held,
                    posting,
                    &namespace,
                    &namespace.pair(&read),
                    &request
                ),
                Ok(ReportAdmission::ReadOriginal)
            ));
        },
    )
    .unwrap();
    for which in [0, 1] {
        with_fixture_selected_posting(&profile, &saved["first"], which, |held, posting| {
            let namespace = FixtureNamespace::new(&profile, &directory, held.applicant);
            let read = namespace.files(false);
            let exact = |request: &ReportRequest| {
                json!(read_recorded_original(
                    namespace.pair(&read),
                    &namespace,
                    held,
                    posting,
                    request
                ))
            };
            assert_eq!(exact(&originals[which].0), originals[which].1);
            assert_eq!(exact(&originals[1 - which].0)["kind"], "unavailable");
            let mut changed = json!(originals[which].0);
            changed["applicationDate"] = json!("2028-03-01");
            assert_eq!(
                exact(&serde_json::from_value(changed).unwrap())["kind"],
                "unavailable"
            );
            let mut unseen = json!(originals[which].0);
            unseen["requestId"] = json!(Uuid::new_v4());
            assert_eq!(
                exact(&serde_json::from_value(unseen).unwrap())["kind"],
                "unconfirmed"
            );
            let page = read_existing(Some(namespace.pair(&read)), &namespace, held, posting, None)
                .unwrap();
            assert_eq!(json!(page.reports), json!([originals[which].1["report"]]));
        });
    }
    assert_eq!(file_bytes(&profile.join(&directory)), stored);
    assert_eq!(file_bytes(&profile), baseline);
    assert_eq!(
        crate::goal_agent::tests::saved_mail_applications(&profile, goal),
        original_attempt
    );
    assert_eq!(
        crate::goal_agent::history::check(
            &profile,
            serde_json::from_value(json!({"version":1,"operationId":import_request})).unwrap()
        )
        .unwrap(),
        imported
    );
}

#[test]
#[ignore = "requires the original fixture and native report journal finalization"]
fn navigation_and_selection_withdrawal_at_report_settlement_preserve_the_exact_original_outcome() {
    use crate::saved_goal_entries::with_fixture_navigation_during_save;
    use std::{
        cell::{Cell, RefCell},
        sync::atomic::Ordering,
    };
    let source = PathBuf::from(std::env::var_os("KAREERO_PRIOR_APPLICATION_FIXTURE").unwrap());
    let saved: Value =
        serde_json::from_slice(&fs::read(source.join("saved-official-occurrences.json")).unwrap())
            .unwrap();
    for cut in [
        None,
        Some(PreparedPairUse::BeforeHeaderInvalidation),
        Some(PreparedPairUse::AfterHeaderSync),
    ] {
        let scratch = tempfile::tempdir().unwrap();
        let profile = scratch.path().join("app-profile");
        fs::create_dir(&profile).unwrap();
        fs::set_permissions(&profile, fs::Permissions::from_mode(0o700)).unwrap();
        for name in file_bytes(&source.join("app-profile")).keys() {
            fs::copy(source.join("app-profile").join(name), profile.join(name)).unwrap();
        }
        let originals = file_bytes(&profile);
        let dir = "report-writer";
        fs::create_dir(profile.join(dir)).unwrap();
        fs::set_permissions(profile.join(dir), fs::Permissions::from_mode(0o700)).unwrap();
        let original_request = RefCell::new(None);
        let notified = Cell::new(false);
        let save = |held: &HeldSavedGoal<'_>,
                    posting: &OwnedPosting,
                    form: &OriginalReportForm,
                    at_cut: &dyn Fn(PreparedPairUse) -> bool| {
            let namespace = FixtureNamespace::new(&profile, dir, held.applicant);
            namespace.create_pair();
            let read = namespace.files(false);
            let write = namespace.files(true);
            assert_eq!(
                initialize_original(namespace.pair(&write), &namespace, held, posting),
                PreparedPairResult::CommittedCandidate(())
            );
            let id = form.offer(held, posting).unwrap();
            let request: ReportRequest = serde_json::from_value(
                json!({"requestId":id,"reportedChannel":"email","applicationDate":null}),
            )
            .unwrap();
            let ReportAdmission::First(admitted) = form
                .claim_fixture_request(held, posting, &namespace, &namespace.pair(&read), &request)
                .unwrap()
            else {
                panic!("expected first claim")
            };
            original_request.replace(Some(request));
            // Exercise the report transaction's actual cut after its separate
            // invocation retention has completed under the current selection.
            let admission = ReportSettlementLease::hold(held, posting, &|_| true).unwrap();
            let retained = admitted
                .retain(&namespace, &admission, namespace.pair(&write))
                .ok()
                .expect("the original Save admission should persist before the observed cut");
            let settlement = ReportSettlementLease::hold(held, posting, at_cut).unwrap();
            let result = retained.record(
                &namespace,
                &settlement,
                namespace.pair(&write),
                namespace.pair(&read),
            );
            assert_eq!(
                matches!(result, ReportResult::CommittedOriginal { .. }),
                cut.is_none()
            );
            notified.set(true);
        };
        if let Some(cut) = cut {
            let reached = Cell::new(false);
            let released = with_fixture_report_form(
                &profile,
                &saved["first"],
                0,
                |held, posting, form, active| {
                    save(held, posting, form, &|at| {
                        if at == cut {
                            reached.set(true);
                            active.store(false, Ordering::Release);
                        }
                        active.load(Ordering::Acquire)
                    })
                },
            );
            assert!(released.is_err() && reached.get());
        } else {
            with_fixture_navigation_during_save(&profile, &saved["first"], save);
        }
        assert!(notified.get());
        let request = original_request.into_inner().unwrap();
        let before_read = file_bytes(&profile.join(dir));
        with_fixture_selected_posting(&profile, &saved["first"], 0, |held, posting| {
            let namespace = FixtureNamespace::new(&profile, dir, held.applicant);
            let recovery = read_recorded_original(
                namespace.pair(&namespace.files(false)),
                &namespace,
                held,
                posting,
                &request,
            );
            if cut == Some(PreparedPairUse::BeforeHeaderInvalidation) {
                assert!(matches!(recovery, ReportResult::Unconfirmed));
            } else {
                let wire = json!(recovery);
                assert_eq!(wire["kind"], "committed_original");
                assert_eq!(wire["requestId"], json!(request)["requestId"]);
                assert_eq!(wire["report"]["reportedChannel"], "email");
            }
        });
        assert_eq!(file_bytes(&profile.join(dir)), before_read);
        assert_eq!(file_bytes(&profile), originals);
    }
}

#[path = "aggregate_tests.rs"]
mod aggregate;

#[test]
#[ignore = "requires original saved Campaign occurrences and a native report store"]
fn previous_saves_hold_when_an_earlier_recorded_operation_has_no_admission() {
    let source = PathBuf::from(std::env::var_os("KAREERO_PRIOR_APPLICATION_FIXTURE").unwrap());
    let saved: Value =
        serde_json::from_slice(&fs::read(source.join("saved-official-occurrences.json")).unwrap())
            .unwrap();
    let temp = tempfile::tempdir().unwrap();
    let profile = temp.path();
    fs::set_permissions(profile, fs::Permissions::from_mode(0o700)).unwrap();
    for name in file_bytes(&source.join("app-profile")).keys() {
        fs::copy(source.join("app-profile").join(name), profile.join(name)).unwrap();
    }
    let directory = format!("applicant-writing-{}", Uuid::new_v4().simple());
    fs::create_dir(profile.join(&directory)).unwrap();
    fs::set_permissions(profile.join(&directory), fs::Permissions::from_mode(0o700)).unwrap();

    with_fixture_report_form(
        profile,
        &saved["first"],
        0,
        |held, posting, form, active| {
            let namespace = FixtureNamespace::new(profile, &directory, held.applicant);
            namespace.create_pair();
            let write = namespace.files(true);
            let read = namespace.files(false);
            let selection = ReportSelection::from_entry(held, posting).unwrap();
            let earlier_request = Uuid::new_v4();
            let earlier_report = Uuid::new_v4();
            assert_eq!(
                initialize_original(namespace.pair(&write), &namespace, held, posting),
                PreparedPairResult::CommittedCandidate(()),
            );
            // Model the supported mixed population directly. The old writer's
            // complete report has an exact operation and revision, with no admission.
            assert_eq!(
                write_prepared_pair(namespace.pair(&write), &namespace, |rows| {
                    schema::enable_admissions(rows)?;
                    populate_existing_report(rows, &selection, earlier_report, earlier_request)
                }),
                PreparedPairResult::CommittedCandidate(()),
            );
            let earlier = || {
                json!(recover_recorded_original(
                    namespace.pair(&read),
                    &namespace,
                    held,
                    posting,
                    earlier_request,
                ))
            };
            let expected = earlier();
            assert_eq!(expected["kind"], "committed_original");
            assert_eq!(expected["report"]["reportId"], json!(earlier_report));

            let later_id = form.offer(held, posting).unwrap();
            let later = ReportRequest {
                request_id: later_id,
                reported_channel: ReportedChannel::Email,
                application_date: Some("2028-02-29".into()),
            };
            let ReportAdmission::First(save) = form
                .claim_fixture_request(held, posting, &namespace, &namespace.pair(&read), &later)
                .unwrap()
            else {
                panic!("expected the later deliberate Save")
            };
            let current = |_| active.load(std::sync::atomic::Ordering::Acquire);
            let lease = ReportSettlementLease::hold(held, posting, &current).unwrap();
            let receipt = json!(save.record(
                &namespace,
                &lease,
                namespace.pair(&write),
                namespace.pair(&read),
            ));
            assert_eq!(receipt["kind"], "committed_original");
            assert_eq!(receipt["requestId"], json!(later_id));
            let before = file_bytes(&profile.join(&directory));
            assert!(
                read_previous_report_saves(namespace.pair(&read), &namespace, held, posting)
                    .is_err()
            );
            assert_eq!(earlier(), expected);
            let page = read_existing(Some(namespace.pair(&read)), &namespace, held, posting, None)
                .unwrap();
            assert!(page.continuation.is_none());
            let reports = json!(page.reports);
            let actual = reports.as_array().unwrap();
            assert_eq!(actual.len(), 2);
            assert!(actual.contains(&expected["report"]));
            assert!(actual.contains(&receipt["report"]));
            assert_eq!(file_bytes(&profile.join(&directory)), before);
        },
    )
    .unwrap();
}

#[test]
#[ignore = "requires original saved Campaign occurrences and a native report store"]
fn only_the_writer_fences_an_unconfirmed_original_for_one_exact_retry() {
    use crate::saved_goal_entries::with_fixture_reopened_history;
    use std::cell::Cell;

    let source = PathBuf::from(std::env::var_os("KAREERO_PRIOR_APPLICATION_FIXTURE").unwrap());
    let saved: Value =
        serde_json::from_slice(&fs::read(source.join("saved-official-occurrences.json")).unwrap())
            .unwrap();
    let scratch = tempfile::tempdir().unwrap();
    let profile = scratch.path();
    fs::set_permissions(profile, fs::Permissions::from_mode(0o700)).unwrap();
    for name in file_bytes(&source.join("app-profile")).keys() {
        fs::copy(source.join("app-profile").join(name), profile.join(name)).unwrap();
    }
    let baseline = file_bytes(profile);
    let directory = "report-writer";
    let store = profile.join(directory);
    fs::create_dir(&store).unwrap();
    fs::set_permissions(&store, fs::Permissions::from_mode(0o700)).unwrap();

    with_fixture_reopened_history(
        profile,
        &saved["first"],
        |held, posting, original| {
            let namespace = FixtureNamespace::new(profile, directory, held.applicant);
            namespace.create_pair();
            let read = namespace.files(false);
            let write = namespace.files(true);
            assert_eq!(
                initialize_original(namespace.pair(&write), &namespace, held, posting),
                PreparedPairResult::CommittedCandidate(()),
            );
            let form = &original.form;
            let request = ReportRequest {
                request_id: form.offer(held, posting).unwrap(),
                reported_channel: ReportedChannel::Email,
                application_date: Some("2028-02-29".into()),
            };
            let claim = || {
                form.claim_fixture_request(
                    held,
                    posting,
                    &namespace,
                    &namespace.pair(&read),
                    &request,
                )
            };
            let ReportAdmission::First(admitted) = claim().unwrap() else {
                panic!("expected the original deliberate Save");
            };
            let current = |_| true;
            let lease = ReportSettlementLease::hold(held, posting, &current).unwrap();
            let delayed = admitted
                .retain(&namespace, &lease, namespace.pair(&write))
                .ok()
                .expect("admission persists before the original report commits");
            let check = || {
                read_recorded_original(namespace.pair(&read), &namespace, held, posting, &request)
            };
            let empty_history = || {
                read_existing(Some(namespace.pair(&read)), &namespace, held, posting, None)
                    .unwrap()
                    .reports
                    .is_empty()
            };
            let prepare = |id| {
                serde_json::to_value(prepare_report_retry(
                    &namespace,
                    &lease,
                    form,
                    namespace.pair(&write),
                    namespace.pair(&read),
                    &ReportRequest {
                        request_id: id,
                        ..request.clone()
                    },
                    1,
                ))
                .unwrap()
            };

            let before = file_bytes(&store);
            assert!(empty_history());
            assert!(matches!(check(), ReportResult::Unconfirmed));
            assert!(matches!(claim(), Ok(ReportAdmission::ReadOriginal)));
            assert!(matches!(
                retry_report(
                    &namespace,
                    &lease,
                    form,
                    namespace.pair(&write),
                    namespace.pair(&read),
                    &request,
                    1,
                    Uuid::new_v4(),
                ),
                ReportResult::Unavailable
            ));
            assert_eq!(prepare(Uuid::new_v4())["kind"], "unavailable");
            assert_eq!(file_bytes(&store), before);

            let offered = prepare(request.request_id);
            assert_eq!(offered["kind"], "retry_offered");
            assert!(matches!(check(), ReportResult::ProvedAbsent));
            assert!(empty_history());
            assert!(matches!(
                delayed.record(
                    &namespace,
                    &lease,
                    namespace.pair(&write),
                    namespace.pair(&read)
                ),
                ReportResult::ProvedAbsent
            ));
            assert!(empty_history());
            let previous =
                read_previous_report_saves(namespace.pair(&read), &namespace, held, posting)
                    .unwrap();
            assert_eq!(
                json!(previous),
                json!([{
                    "requestId": request.request_id, "saveNumber": 1, "state": "proved_absent",
                    "reportedChannel": "email", "applicationDate": "2028-02-29", "receipt": null,
                }])
            );
            let old_consent: Uuid = serde_json::from_value(offered["consentId"].clone()).unwrap();
            (request, old_consent, held.child_generation)
        },
        |held, posting, original, (request, old_consent, earlier_child)| {
            assert_ne!(held.child_generation, earlier_child);
            let namespace = FixtureNamespace::new(profile, directory, held.applicant);
            let read = namespace.files(false);
            let write = namespace.files(true);
            let form = &original.form;
            let active = Cell::new(true);
            let current = |_| active.get();
            let lease = ReportSettlementLease::hold(held, posting, &current).unwrap();
            let check = |submitted: &ReportRequest| {
                read_recorded_original(namespace.pair(&read), &namespace, held, posting, submitted)
            };
            let retry = |consent, submitted: &ReportRequest| {
                retry_report(
                    &namespace,
                    &lease,
                    form,
                    namespace.pair(&write),
                    namespace.pair(&read),
                    submitted,
                    1,
                    consent,
                )
            };
            let prepare = || {
                serde_json::to_value(prepare_report_retry(
                    &namespace,
                    &lease,
                    form,
                    namespace.pair(&write),
                    namespace.pair(&read),
                    &request,
                    1,
                ))
                .unwrap()
            };
            let consent_of = |response: Value| {
                assert_eq!(response["kind"], "retry_offered");
                serde_json::from_value::<Uuid>(response["consentId"].clone()).unwrap()
            };

            let fenced = file_bytes(&store);
            assert!(matches!(check(&request), ReportResult::ProvedAbsent));
            assert!(matches!(
                retry(old_consent, &request),
                ReportResult::Unavailable
            ));
            let consent = consent_of(prepare());
            assert_ne!(consent, old_consent);
            assert_eq!(consent_of(prepare()), consent);
            assert!(matches!(
                retry(old_consent, &request),
                ReportResult::Unavailable
            ));
            active.set(false);
            assert!(matches!(
                retry(consent, &request),
                ReportResult::Unavailable
            ));
            active.set(true);
            for changed in [
                ReportRequest {
                    application_date: Some("2028-03-01".into()),
                    ..request.clone()
                },
                ReportRequest {
                    reported_channel: ReportedChannel::Unknown,
                    ..request.clone()
                },
                ReportRequest {
                    request_id: Uuid::new_v4(),
                    ..request.clone()
                },
            ] {
                assert!(matches!(
                    retry(consent, &changed),
                    ReportResult::Unavailable
                ));
            }
            assert_eq!(file_bytes(&store), fenced);

            let receipt = json!(retry(consent, &request));
            assert_eq!(receipt["kind"], "committed_original", "{receipt}");
            assert_eq!(receipt["requestId"], json!(request.request_id));
            assert_eq!(
                receipt["posting"]["sourceUrl"],
                saved["first"]["occurrences"][0]["sourceUrl"]
            );
            let report = &receipt["report"];
            assert_eq!(report["origin"], "applicant_reported");
            assert_eq!(report["revision"], 1);
            assert_eq!(report["reportedChannel"], "email");
            assert_eq!(report["applicationDate"], "2028-02-29");
            let committed = file_bytes(&store);
            assert_eq!(json!(check(&request)), receipt);
            assert_eq!(json!(retry(consent, &request)), receipt);
            assert_eq!(prepare(), receipt);
            assert!(
                form.claim_fixture_request(
                    held,
                    posting,
                    &namespace,
                    &namespace.pair(&read),
                    &request
                )
                .is_err()
            );
            let page = read_existing(Some(namespace.pair(&read)), &namespace, held, posting, None)
                .unwrap();
            assert!(page.continuation.is_none());
            assert_eq!(json!(page.reports), json!([report]));
            let reopened_read = namespace.files(false);
            assert_eq!(
                json!(recover_recorded_original(
                    namespace.pair(&reopened_read),
                    &namespace,
                    held,
                    posting,
                    request.request_id
                )),
                receipt
            );
            assert_eq!(file_bytes(&store), committed);
        },
    );
    assert_eq!(file_bytes(profile), baseline);
}

/// A fresh owner-only test profile containing two independently saved synthetic
/// official occurrences. The report tests never depend on an external fixture
/// or a current real applicant.
fn personal_report_fixture() -> (tempfile::TempDir, PathBuf, Value) {
    use std::os::unix::fs::DirBuilderExt;

    let base = std::env::var_os("KAREERO_TEST_OWNER_DIRECTORY")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let scratch = tempfile::Builder::new()
        .prefix("personal-report-storage-")
        .tempdir_in(base)
        .unwrap();
    let profile = scratch.path().join("profile");
    fs::DirBuilder::new().mode(0o700).create(&profile).unwrap();
    let (goal, occurrences) = crate::campaign::save_personal_report_occurrences(&profile);
    let owner = json!({
        "owner": Uuid::new_v4(),
        "goal": goal,
        "occurrences": occurrences.map(|row| json!({"candidate": {
            "campaignId": row.campaign_id,
            "assessmentId": row.assessment_id,
        }})),
    });
    fs::DirBuilder::new()
        .mode(0o700)
        .create(profile.join("report-writer"))
        .unwrap();
    (scratch, profile, owner)
}

#[test]
fn report_retention_refuses_replacement_and_the_twenty_first_original() {
    let (_scratch, profile, owner) = personal_report_fixture();
    let profile = profile.as_path();
    let directory = "report-writer";

    use crate::saved_goal_entries::with_fixture_reopened_history;

    with_fixture_reopened_history(
        profile,
        &owner,
        |held, posting, original| {
            let form = &original.form;
            let namespace = FixtureNamespace::new(profile, directory, held.applicant);
            let unused = read_personal_reports(None, &namespace, held, posting).unwrap();
            assert_eq!(json!(unused)["newReport"], "offered");
            assert!(file_bytes(&profile.join(directory)).is_empty());
            namespace.create_pair();
            let read = namespace.files(false);
            let write = namespace.files(true);
            assert_eq!(
                initialize_original(namespace.pair(&write), &namespace, held, posting),
                PreparedPairResult::CommittedCandidate(()),
            );
            let lease = ReportSettlementLease::hold(held, posting, &|_| true).unwrap();
            let read_personal = || {
                let mut projection =
                    read_personal_reports(Some(namespace.pair(&read)), &namespace, held, posting)
                        .unwrap();
                form.limit_offer_to_current(held, posting, &mut projection)
                    .unwrap();
                projection
            };
            let claim_bypassing_offer = || {
                let form = OriginalReportForm::default();
                let request = ReportRequest {
                    request_id: form.offer(held, posting).unwrap(),
                    reported_channel: ReportedChannel::Unknown,
                    application_date: None,
                };
                let ReportAdmission::First(admission) = form
                    .claim_fixture_request(
                        held,
                        posting,
                        &namespace,
                        &namespace.pair(&read),
                        &request,
                    )
                    .unwrap()
                else {
                    panic!("expected a new native claim")
                };
                (request, admission)
            };
            let mut requests = Vec::new();
            for number in 1..=20 {
                let projection = read_personal();
                let request = ReportRequest {
                    request_id: form.offer_fresh(held, posting, &projection).unwrap(),
                    reported_channel: ReportedChannel::Unknown,
                    application_date: None,
                };
                assert_eq!(
                    form.offer_fresh(held, posting, &projection).unwrap(),
                    request.request_id
                );
                let invalid = ReportRequest {
                    application_date: Some("2029-02-29".into()),
                    ..request.clone()
                };
                assert!(form.validate_save(held, posting, &invalid).is_err());
                assert!(form.validate_save(held, posting, &request).unwrap());
                assert!(!form.validate_save(held, posting, &request).unwrap());
                assert!(
                    form.validate_save(
                        held,
                        posting,
                        &ReportRequest {
                            reported_channel: ReportedChannel::Email,
                            ..request.clone()
                        }
                    )
                    .is_err()
                );
                assert!(!read_personal().new_report_offered());
                let ReportAdmission::First(admission) = form
                    .claim(held, posting, &namespace, &namespace.pair(&read), &request)
                    .unwrap()
                else {
                    panic!("expected a new native claim")
                };
                let retained = admission
                    .retain(&namespace, &lease, namespace.pair(&write))
                    .ok()
                    .expect("an admission at or below the bound should be durable");
                if number == 1 {
                    let before_replacement = file_bytes(&profile.join(directory));
                    let pending = read_personal();
                    assert!(!pending.new_report_offered());
                    assert_eq!(json!(pending)["originals"][0]["state"], "unconfirmed");
                    assert!(form.offer_fresh(held, posting, &read_personal()).is_err());
                    let (_, replacement) = claim_bypassing_offer();
                    assert!(matches!(
                        replacement.retain(&namespace, &lease, namespace.pair(&write)),
                        Err(AdmissionFailure::Unavailable)
                    ));
                    assert_eq!(file_bytes(&profile.join(directory)), before_replacement);
                }
                if number == 20 {
                    let before_twentieth = json!(read_personal());
                    assert!(before_twentieth.get("newReport").is_none());
                    let offered = json!(prepare_report_retry(
                        &namespace,
                        &lease,
                        form,
                        namespace.pair(&write),
                        namespace.pair(&read),
                        &request,
                        20,
                    ));
                    assert_eq!(offered["kind"], "retry_offered");
                    let consent = serde_json::from_value(offered["consentId"].clone()).unwrap();
                    let receipt = json!(retry_report(
                        &namespace,
                        &lease,
                        form,
                        namespace.pair(&write),
                        namespace.pair(&read),
                        &request,
                        20,
                        consent,
                    ));
                    assert_eq!(receipt["kind"], "committed_original");
                    assert_eq!(
                        json!(retained.record(
                            &namespace,
                            &lease,
                            namespace.pair(&write),
                            namespace.pair(&read),
                        )),
                        receipt
                    );
                } else {
                    assert!(matches!(
                        retained.record(
                            &namespace,
                            &lease,
                            namespace.pair(&write),
                            namespace.pair(&read)
                        ),
                        ReportResult::CommittedOriginal { .. }
                    ));
                }
                requests.push(request);
            }
            let before_extra = file_bytes(&profile.join(directory));
            assert!(!read_personal().new_report_offered());
            assert!(form.offer_fresh(held, posting, &read_personal()).is_err());
            let (_, extra) = claim_bypassing_offer();
            assert!(matches!(
                extra.retain(&namespace, &lease, namespace.pair(&write)),
                Err(AdmissionFailure::Unavailable)
            ));
            assert_eq!(file_bytes(&profile.join(directory)), before_extra);
            (requests, held.applicant)
        },
        |held, posting, _, (requests, enrolled)| {
            assert_eq!(held.applicant, enrolled);
            let namespace = FixtureNamespace::new(profile, directory, held.applicant);
            let read = namespace.files(false);
            let previous =
                read_previous_report_saves(namespace.pair(&read), &namespace, held, posting)
                    .expect("all original operations remain reachable at the admission bound");
            let previous = json!(previous);
            let personal = json!(
                read_personal_reports(Some(namespace.pair(&read)), &namespace, held, posting)
                    .unwrap()
            );
            assert_eq!(personal["kind"], "available");
            assert!(personal.get("newReport").is_none());
            assert_eq!(personal["originals"], previous);
            let reports = personal["reports"].as_array().unwrap();
            assert_eq!(reports.len(), 20);
            assert!(
                reports
                    .windows(2)
                    .all(|pair| pair[0]["reportId"].as_str() < pair[1]["reportId"].as_str())
            );
            for (index, request) in requests.iter().enumerate() {
                assert_eq!(previous[index]["saveNumber"], index + 1);
                assert_eq!(previous[index]["requestId"], json!(request.request_id));
                let checked = json!(read_admitted_original(
                    namespace.pair(&read),
                    &namespace,
                    held,
                    posting,
                    request
                ));
                assert_eq!(previous[index]["receipt"], checked);
                assert_eq!(checked["kind"], "committed_original");
            }
        },
    );
}

#[test]
fn first_report_format_holds_the_live_posting_at_the_pager_commit_cut() {
    use std::{
        cell::Cell,
        sync::atomic::{AtomicBool, Ordering},
    };

    struct RevokePosting<'a> {
        namespace: &'a FixtureNamespace,
        active: &'a AtomicBool,
        reached: &'a AtomicBool,
    }
    impl PreparedPairCustody for RevokePosting<'_> {
        fn originals_current(&self, at: PreparedPairUse) -> bool {
            if at == PreparedPairUse::BeforeHeaderInvalidation {
                self.reached.store(true, Ordering::Release);
                self.active.store(false, Ordering::Release);
            }
            // File and writing-owner custody remain valid. Only the original
            // selected posting is lost at this pager cut.
            self.namespace.originals_current(at)
        }
    }
    impl ReportWritingNamespace for RevokePosting<'_> {
        fn selection(&self) -> ApplicantSelection {
            self.namespace.selection()
        }
        fn original_profile(&self) -> &File {
            self.namespace.original_profile()
        }
        fn original_workspace(&self) -> &File {
            self.namespace.original_workspace()
        }
        fn committed_writing_directory(&self) -> &File {
            self.namespace.committed_writing_directory()
        }
        fn originals_current_with(&self, at: PreparedPairUse, own: &dyn Fn() -> bool) -> bool {
            self.originals_current(at) && own()
        }
        fn admit_content_writes_with(&self, own: &dyn Fn() -> bool) -> bool {
            self.originals_current_with(PreparedPairUse::OriginalObjects, own)
                && self.admit_content_writes()
                && self.originals_current_with(PreparedPairUse::OriginalObjects, own)
        }
    }

    let (_scratch, profile, owner) = personal_report_fixture();
    let profile = profile.as_path();
    let directory = "report-writer";

    let reached = AtomicBool::new(false);
    let original_enrollment = Cell::new(None);
    let released = with_fixture_report_form(profile, &owner, 0, |held, posting, _, active| {
        original_enrollment.set(Some(held.applicant));
        let namespace = FixtureNamespace::new(profile, directory, held.applicant);
        namespace.create_pair();
        let files = namespace.files(true);
        let custody = RevokePosting {
            namespace: &namespace,
            active,
            reached: &reached,
        };
        assert_ne!(
            initialize_original(namespace.pair(&files), &custody, held, posting),
            PreparedPairResult::CommittedCandidate(()),
        );
    });
    assert!(released.is_err() && reached.load(Ordering::Acquire));
    // The vanished posting cannot complete a valid schema even for the same
    // original physical pair and enrollment; no later fixture can mask success.
    let enrolled = original_enrollment
        .get()
        .expect("the original enrollment was held");
    {
        let namespace = FixtureNamespace::new(profile, directory, enrolled);
        let files = namespace.files(false);
        let pair = namespace.pair(&files);
        let physical = physical_scope(&pair, &namespace).unwrap();
        assert!(
            read_prepared_pair(pair, &namespace, |rows| {
                schema::validate(rows, enrolled.applicant_id, &physical)
            })
            .is_err()
        );
    }
    // Independently obtain a fresh selected posting after the refused operation.
    with_fixture_selected_posting(profile, &owner, 0, |held, posting| {
        let namespace = FixtureNamespace::new(profile, directory, held.applicant);
        let files = namespace.files(false);
        assert!(
            read_existing(
                Some(namespace.pair(&files)),
                &namespace,
                held,
                posting,
                None
            )
            .is_err(),
            "lost posting authority cannot complete the first schema"
        );
    });
}

#[test]
fn ordinary_check_requires_its_original_admission_but_preserves_legacy_receipts() {
    let (_scratch, profile, owner) = personal_report_fixture();
    let profile = profile.as_path();
    let directory = "report-writer";

    use crate::saved_goal_entries::with_fixture_reopened_history;

    with_fixture_reopened_history(
        profile,
        &owner,
        |held, posting, _| {
            let namespace = FixtureNamespace::new(profile, directory, held.applicant);
            namespace.create_pair();
            let read = namespace.files(false);
            let write = namespace.files(true);
            assert_eq!(
                initialize_original(namespace.pair(&write), &namespace, held, posting),
                PreparedPairResult::CommittedCandidate(()),
            );
            let settlement = ReportSettlementLease::hold(held, posting, &|_| true).unwrap();
            let mut receipts = Vec::new();
            for channel in [ReportedChannel::Email, ReportedChannel::Other] {
                let form = OriginalReportForm::default();
                let request = ReportRequest {
                    request_id: form.offer(held, posting).unwrap(),
                    reported_channel: channel,
                    application_date: Some("2028-02-29".into()),
                };
                let ReportAdmission::First(admitted) = form
                    .claim_fixture_request(
                        held,
                        posting,
                        &namespace,
                        &namespace.pair(&read),
                        &request,
                    )
                    .unwrap()
                else {
                    panic!("expected a deliberate native admission")
                };
                let receipt = json!(admitted.record(
                    &namespace,
                    &settlement,
                    namespace.pair(&write),
                    namespace.pair(&read)
                ));
                assert_eq!(receipt["kind"], "committed_original");
                receipts.push((request, receipt));
            }
            (receipts, held.applicant)
        },
        |held, posting, _, (receipts, enrolled)| {
            assert_eq!(held.applicant, enrolled);
            let namespace = FixtureNamespace::new(profile, directory, held.applicant);
            let read = namespace.files(false);
            let write = namespace.files(true);
            let ordinary_check = |request: &ReportRequest| {
                json!(read_admitted_original(
                    namespace.pair(&read),
                    &namespace,
                    held,
                    posting,
                    request
                ))
            };
            let historical_check = |request: &ReportRequest| {
                json!(recover_recorded_original(
                    namespace.pair(&read),
                    &namespace,
                    held,
                    posting,
                    request.request_id
                ))
            };
            let legacy_submitted_check = |request: &ReportRequest| {
                json!(read_recorded_original(
                    namespace.pair(&read),
                    &namespace,
                    held,
                    posting,
                    request
                ))
            };
            for (request, receipt) in &receipts {
                assert_eq!(ordinary_check(request), *receipt);
                assert_eq!(historical_check(request), *receipt);
                let changed = ReportRequest {
                    application_date: None,
                    ..request.clone()
                };
                assert_eq!(ordinary_check(&changed)["kind"], "unavailable");
            }

            let damage_cases = [
                "DELETE FROM report_admissions WHERE request=?1",
                "UPDATE report_admissions SET enrollment=NULL,selection=NULL,window=NULL,parent=NULL,
                    child=NULL,channel=NULL,application_date=NULL WHERE request=?1",
            ];
            for ((request, receipt), damage) in receipts.iter().zip(damage_cases) {
                assert_eq!(
                    write_prepared_pair(namespace.pair(&write), &namespace, |rows| {
                        Ok(rows.execute(damage, [request.request_id.as_bytes()])?)
                    }),
                    PreparedPairResult::CommittedCandidate(1),
                );
                let before = file_bytes(&profile.join(directory));
                assert!(
                    read_personal_reports(Some(namespace.pair(&read)), &namespace, held, posting)
                        .is_err()
                );
                assert_eq!(ordinary_check(request)["kind"], "unavailable");
                assert_eq!(historical_check(request), *receipt);
                assert_eq!(legacy_submitted_check(request), *receipt);
                assert_eq!(file_bytes(&profile.join(directory)), before);
            }
        },
    );
}

#[path = "amendment_tests.rs"]
mod amendment;

#[test]
fn explicit_report_resolution_preserves_writer_order_and_rolls_back_a_spent_fence_with_its_insert()
{
    for original_wins in [true, false] {
        let (_scratch, profile, owner) = personal_report_fixture();
        let (original, posting_reference) = with_fixture_report_form(&profile, &owner, 0, |held, posting, form, _| {
            let namespace = FixtureNamespace::new(&profile, "report-writer", held.applicant);
            namespace.create_pair();
            let read = namespace.files(false);
            let write = namespace.files(true);
            assert_eq!(
                initialize_original(namespace.pair(&write), &namespace, held, posting),
                PreparedPairResult::CommittedCandidate(())
            );
            let lease = ReportSettlementLease::hold(held, posting, &|_| true).unwrap();
            let request = ReportRequest {
                request_id: form.offer(held, posting).unwrap(),
                reported_channel: ReportedChannel::Email,
                application_date: Some("2028-02-29".into()),
            };
            assert!(form.validate_save(held, posting, &request).unwrap());
            let ReportAdmission::First(admission) = form
                .claim(held, posting, &namespace, &namespace.pair(&read), &request)
                .unwrap()
            else {
                panic!("expected deliberate original admission");
            };
            let retained = admission.retain(&namespace, &lease, namespace.pair(&write)).ok().unwrap();
            let prepare = |submitted: &ReportRequest, number| {
                serde_json::to_value(prepare_report_retry(
                    &namespace, &lease, form, namespace.pair(&write), namespace.pair(&read), submitted, number,
                )).unwrap()
            };
            let retry = |submitted: &ReportRequest, number, consent| {
                serde_json::to_value(retry_report(
                    &namespace, &lease, form, namespace.pair(&write), namespace.pair(&read), submitted, number, consent,
                )).unwrap()
            };
            let previous = || {
                serde_json::to_value(read_previous_report_saves(namespace.pair(&read), &namespace, held, posting).unwrap()).unwrap()
            };
            let counts = || {
                read_prepared_pair(namespace.pair(&read), &namespace, |rows| {
                    let has_fences = schema::has_invocation_fences(rows)?;
                    let (requests, reports, revisions) = rows.query_row(
                        "SELECT (SELECT count(*) FROM report_admissions),
                                (SELECT count(*) FROM applicant_reports), (SELECT count(*) FROM report_revisions)",
                        [], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?)),
                    )?;
                    let (fences, spent): (i64, i64) = if has_fences {
                        rows.query_row(
                            "SELECT count(*), count(retry_invocation) FROM report_invocation_fences",
                            [], |r| Ok((r.get(0)?, r.get(1)?)),
                        )?
                    } else { (0, 0) };
                    Ok((requests, reports, revisions, fences, spent))
                }).unwrap()
            };
            let bytes = || file_bytes(&profile.join("report-writer"));
            let pending = bytes();
            let unavailable = json!({"kind":"unavailable"});
            assert_eq!(previous()[0]["state"], "unconfirmed");
            assert_eq!(counts(), (1, 0, 0, 0, 0));
            for crossed in [
                ReportRequest { request_id: Uuid::new_v4(), ..request.clone() },
                ReportRequest { reported_channel: ReportedChannel::Unknown, ..request.clone() },
                ReportRequest { application_date: None, ..request.clone() },
            ] {
                assert_eq!(prepare(&crossed, 1), unavailable);
            }
            for number in [0, 2, i64::MAX] {
                assert_eq!(prepare(&request, number), unavailable);
            }
            assert_eq!(retry(&request, 1, Uuid::new_v4()), unavailable);
            assert_eq!(bytes(), pending);

            if original_wins {
                let receipt = serde_json::to_value(retained.record(
                    &namespace, &lease, namespace.pair(&write), namespace.pair(&read)
                )).unwrap();
                assert_eq!(receipt["kind"], "committed_original");
                assert_eq!(prepare(&request, 1), receipt);
                assert_eq!(counts(), (1, 1, 1, 0, 0));
                assert_eq!(previous()[0]["receipt"], receipt);
                return (request, json!(posting.reference(held.goal)));
            }

            let offered = prepare(&request, 1);
            let consent: Uuid = serde_json::from_value(offered["consentId"].clone()).unwrap();
            assert_eq!(offered, json!({
                "kind":"retry_offered","posting":posting.reference(held.goal),
                "request":request,"saveNumber":1,"consentId":consent
            }));
            assert_eq!(counts(), (1, 0, 0, 1, 0));
            assert_eq!(previous()[0]["state"], "proved_absent");
            let fenced = bytes();
            assert_eq!(retry(&request, 2, consent), unavailable);
            assert_eq!(retry(&ReportRequest { application_date: None, ..request.clone() }, 1, consent), unavailable);
            assert_eq!(bytes(), fenced);
            assert!(matches!(retained.record(
                &namespace, &lease, namespace.pair(&write), namespace.pair(&read)
            ), ReportResult::ProvedAbsent));

            assert!(matches!(rollback_retry_before_insert(
                &namespace, &lease, form, namespace.pair(&write), namespace.pair(&read),
                RetryInput { request: &request, save_number: 1, consent_id: consent },
            ), ReportResult::ProvedAbsent));
            assert_eq!(counts(), (1, 0, 0, 1, 0));
            assert_eq!(previous()[0]["state"], "proved_absent");
            assert_eq!(retry(&request, 1, consent)["kind"], "proved_absent");
            let new_consent: Uuid = serde_json::from_value(prepare(&request, 1)["consentId"].clone()).unwrap();
            assert_ne!(new_consent, consent);
            assert_eq!(retry(&request, 1, consent), unavailable);
            let receipt = retry(&request, 1, new_consent);
            assert_eq!(receipt["kind"], "committed_original");
            assert_eq!(receipt["requestId"], json!(request.request_id));
            assert_eq!(receipt["report"]["reportedChannel"], "email");
            assert_eq!(receipt["report"]["applicationDate"], "2028-02-29");
            assert_eq!(retry(&request, 1, new_consent), receipt);
            assert_eq!(prepare(&request, 1), receipt);
            assert_eq!(counts(), (1, 1, 1, 1, 1));
            assert_eq!(previous()[0]["saveNumber"], 1);
            assert_eq!(previous()[0]["receipt"], receipt);
            (request, json!(posting.reference(held.goal)))
        }).unwrap();
        let before_namesake = file_bytes(&profile.join("report-writer"));
        with_fixture_report_form(&profile, &owner, 1, |held, posting, form, _| {
            let other = json!(posting.reference(held.goal));
            assert_eq!(other["title"], posting_reference["title"]);
            assert_ne!(other["sourceUrl"], posting_reference["sourceUrl"]);
            let namespace = FixtureNamespace::new(&profile, "report-writer", held.applicant);
            let lease = ReportSettlementLease::hold(held, posting, &|_| true).unwrap();
            let read = namespace.files(false);
            let write = namespace.files(true);
            assert_eq!(
                json!(prepare_report_retry(
                    &namespace,
                    &lease,
                    form,
                    namespace.pair(&write),
                    namespace.pair(&read),
                    &original,
                    1,
                ))["kind"],
                "unavailable"
            );
        })
        .unwrap();
        assert_eq!(file_bytes(&profile.join("report-writer")), before_namesake);
    }
}
