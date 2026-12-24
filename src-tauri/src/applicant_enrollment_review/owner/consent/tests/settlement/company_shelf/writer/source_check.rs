use super::*;
use crate::applicant_enrollment_bootstrap::linux::{
    Unconfirmed,
    company_shelf::follow::{
        CompanyCheckStatus, CompanyDetail, SavedCompany, SourceCheckCut, SourceCheckResponse,
        SourceEvidence,
    },
};
use std::{
    cell::RefCell,
    ffi::CString,
    io::{ErrorKind, Read},
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::ffi::OsStrExt,
    },
};

struct OriginalSourceFixture {
    config: PathBuf,
    location: PathBuf,
    pair: PathBuf,
    initial: Frame,
    original: ConfirmedFollow,
    receipt: FollowReceipt,
}

impl OriginalSourceFixture {
    fn install() -> Option<Self> {
        Self::install_page(URL, URL, None)
    }

    fn install_page(url: &str, final_url: &str, registration: Option<&str>) -> Option<Self> {
        let (location, config) = isolated_application_paths()?;
        confirm_with_original_writing(&location, &config);
        let initial = start_frame(&config, &location);
        let prefix = original_bytes(&config).1;
        let mut reviewed = input(&initial, goal(&location));
        reviewed.observation.source_url = url.into();
        reviewed.observation.final_url = final_url.into();
        if let Some(registration) = registration {
            let quoted = serde_json::to_string(registration).unwrap();
            reviewed.observation.source_proof = PROOF
                .replace(r#""qualifier":null"#, &format!(r#""qualifier":{quoted}"#))
                .replace(
                    r#""source_authority":"https://alder.example/works""#,
                    r#""source_authority":"https://alder.example/""#,
                )
                .replace(
                    r#""jurisdiction":null"#,
                    r#""jurisdiction":"Synthetic jurisdiction""#,
                )
                .replace(
                    r#""organization_identifier":null"#,
                    &format!(r#""organization_identifier":{quoted}"#),
                );
        }
        let original = reviewed.freeze().unwrap();
        let receipt = submit_follow(&config, &location, &original).unwrap();
        assert_eq!(receipt.outcome, FollowOutcome::Saved);
        let pair = pair_location(
            &config,
            &location,
            &initial,
            &frames(&original_bytes(&config).1, &prefix),
        );
        Some(Self {
            config,
            location,
            pair,
            initial,
            original,
            receipt,
        })
    }

    fn read(
        &self,
        original: &ConfirmedFollow,
        receipt: FollowReceipt,
    ) -> (SavedCompany, CompanyDetail) {
        write_company_follow(
            &self.config,
            &self.location,
            original,
            &|selection, goal| held(original, selection, goal),
            |_, _, _| panic!("the previously committed Follow must remain passive"),
            |rows, ready| {
                assert!(follow::confirm(rows, ready, original)? == receipt);
                let company = follow::saved_companies(rows, ready, original.goal())?
                    .into_iter()
                    .find(|company| company.original_receipt().receipt() == &receipt)
                    .ok_or(PrivateStoreUnavailable)?;
                let detail = follow::read_company(rows, ready, original.goal(), &company)?;
                Ok((company, detail))
            },
        )
        .unwrap()
    }

    fn apply(
        &self,
        company: &SavedCompany,
        expected: &SourceEvidence,
        response: SourceCheckResponse,
        pre_effect: &dyn Fn(SourceCheckCut) -> bool,
    ) -> Result<CompanyCheckStatus, Unconfirmed> {
        crate::applicant_enrollment_bootstrap::linux::anchor::with_original_source_writer(
            &self.config,
            &self.location,
            |writer| {
                writer
                    .check_company_source(
                        self.original.goal(),
                        company,
                        expected,
                        response,
                        &|selection, goal| held(&self.original, selection, goal),
                        pre_effect,
                    )
                    .map(|committed| committed.status())
            },
        )
    }

    fn store(&self) -> [Vec<u8>; 2] {
        [
            "followed-companies.sqlite3",
            "followed-companies.sqlite3-journal",
        ]
        .map(|name| fs::read(self.pair.join(name)).unwrap())
    }
}

fn held(original: &ConfirmedFollow, selection: &ApplicantSelection, goal: Uuid) -> bool {
    selection.applicant_id == original.owner().applicant
        && selection.enrollment_generation == original.owner().enrollment
        && selection.selection_generation == original.owner().selection
        && goal == original.goal()
}

// Independent kernel observation of the exact fixture files while a review
// can still go stale. Discard the watch only on our actual pager admission.
struct BeforeSourceEffect {
    pending: RefCell<Option<File>>,
    admissions: Cell<u32>,
}

impl BeforeSourceEffect {
    fn observe(pair: &Path) -> Self {
        let fd = unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) };
        assert!(fd >= 0);
        let file = unsafe { File::from_raw_fd(fd) };
        for leaf in [
            "followed-companies.sqlite3",
            "followed-companies.sqlite3-journal",
        ] {
            let path = pair.join(leaf);
            let name = CString::new(path.as_os_str().as_bytes()).unwrap();
            let mask =
                libc::IN_MODIFY | libc::IN_CLOSE_WRITE | libc::IN_DELETE_SELF | libc::IN_MOVE_SELF;
            assert!(unsafe { libc::inotify_add_watch(file.as_raw_fd(), name.as_ptr(), mask) } >= 0);
        }
        Self {
            pending: RefCell::new(Some(file)),
            admissions: Cell::new(0),
        }
    }

    fn current(&self) -> bool {
        let mut pending = self.pending.borrow_mut();
        if let Some(file) = pending.as_mut() {
            let event = file.read(&mut [0u8; 1024]);
            if event.is_err_and(|error| error.kind() == ErrorKind::WouldBlock) {
                return true;
            }
        }
        drop(pending.take());
        false
    }

    fn at(&self, cut: SourceCheckCut) -> bool {
        if !self.current() {
            return false;
        }
        if cut == SourceCheckCut::BeginOwnChanges {
            drop(self.pending.borrow_mut().take());
            self.admissions.set(self.admissions.get() + 1);
        }
        true
    }
}

#[test]
fn existing_source_check_keeps_the_original_follow_and_retains_changed_evidence() {
    let Some(fixture) = OriginalSourceFixture::install() else {
        return;
    };
    let other = input(&fixture.initial, goal(&fixture.location))
        .freeze()
        .unwrap();
    let other_receipt = submit_follow(&fixture.config, &fixture.location, &other).unwrap();
    assert_eq!(fixture.receipt.company, other_receipt.company);
    assert_ne!(fixture.receipt.association, other_receipt.association);
    let account_before = original_bytes(&fixture.config);
    let (_, other_before) = fixture.read(&other, other_receipt);
    let (company, original) = fixture.read(&fixture.original, fixture.receipt);
    assert_eq!(original.expected.current().source_url, URL);
    assert!(original.expected.saved() == &company);
    let mut same_page = original.current.clone();
    same_page.observed_at += 60;
    same_page.source_body_digest = [0x12; 32];
    let watch = BeforeSourceEffect::observe(&fixture.pair);
    assert_eq!(
        fixture
            .apply(
                &company,
                &original.expected,
                SourceCheckResponse::Page(same_page),
                &|cut| watch.at(cut)
            )
            .unwrap(),
        CompanyCheckStatus::Unchanged
    );
    assert_eq!(watch.admissions.get(), 1);
    let (_, unchanged) = fixture.read(&fixture.original, fixture.receipt);
    assert_eq!(unchanged.check_status, CompanyCheckStatus::Unchanged);
    assert!(unchanged.current == original.current && unchanged.history.is_empty());

    let mut revised = original.current.clone();
    revised.observed_at += 120;
    revised.excerpt = "The original official page now explains the workshop programme.".into();
    revised.publisher_date = Some("2023-11-15".into());
    revised.source_body_digest = [0x13; 32];
    revised.channel = None;
    let watch = BeforeSourceEffect::observe(&fixture.pair);
    assert_eq!(
        fixture
            .apply(
                &company,
                &unchanged.expected,
                SourceCheckResponse::Page(revised.clone()),
                &|cut| watch.at(cut)
            )
            .unwrap(),
        CompanyCheckStatus::Changed
    );
    assert_eq!(watch.admissions.get(), 1);
    let (_, changed) = fixture.read(&fixture.original, fixture.receipt);
    assert_eq!(changed.check_status, CompanyCheckStatus::Changed);
    assert_eq!(changed.reason, REASON);
    assert!(changed.original == original.original && changed.current == revised);
    assert_eq!(changed.history.len(), 1);
    assert!(changed.history[0].observation() == &original.current);
    assert!(changed.history[0].observation().channel.is_some());
    assert!(changed.current.channel.is_none());

    let mut foreign = revised.clone();
    foreign.source_proof = PROOF.replace("Alder Works", "A different publisher");
    foreign.publisher = "A different publisher".into();
    let watch = BeforeSourceEffect::observe(&fixture.pair);
    assert_eq!(
        fixture
            .apply(
                &company,
                &changed.expected,
                SourceCheckResponse::Page(foreign),
                &|cut| watch.at(cut)
            )
            .unwrap(),
        CompanyCheckStatus::WrongPublisher
    );
    let (_, held_source) = fixture.read(&fixture.original, fixture.receipt);
    let watch = BeforeSourceEffect::observe(&fixture.pair);
    assert_eq!(
        fixture
            .apply(
                &company,
                &held_source.expected,
                SourceCheckResponse::Unavailable,
                &|cut| watch.at(cut)
            )
            .unwrap(),
        CompanyCheckStatus::WrongPublisher
    );
    let (_, unresolved) = fixture.read(&fixture.original, fixture.receipt);
    assert_eq!(unresolved.check_status, CompanyCheckStatus::WrongPublisher);
    assert_eq!(unresolved.reason, REASON);
    assert!(unresolved.current == revised && unresolved.history == changed.history);
    assert!(unresolved.original == original.original);
    let watch = BeforeSourceEffect::observe(&fixture.pair);
    assert_eq!(
        fixture
            .apply(
                &company,
                &unresolved.expected,
                SourceCheckResponse::Page(revised.clone()),
                &|cut| watch.at(cut)
            )
            .unwrap(),
        CompanyCheckStatus::Unchanged
    );
    let (_, recovered) = fixture.read(&fixture.original, fixture.receipt);
    assert_eq!(recovered.check_status, CompanyCheckStatus::Unchanged);
    assert!(recovered.current == revised && recovered.history == changed.history);
    assert!(fixture.read(&other, other_receipt).1 == other_before);
    assert_eq!(original_bytes(&fixture.config), account_before);
    println!("\nKAREERO_COMPANY_SHELF_CHECK source original=1 history=1");
}

#[test]
fn source_check_rejects_an_intervening_writer_even_when_its_status_is_identical() {
    let Some(fixture) = OriginalSourceFixture::install() else {
        return;
    };
    let (company, original) = fixture.read(&fixture.original, fixture.receipt);
    let apply_now = |expected: &SourceEvidence, response| {
        let watch = BeforeSourceEffect::observe(&fixture.pair);
        let outcome = fixture.apply(&company, expected, response, &|cut| watch.at(cut));
        assert_eq!(watch.admissions.get(), 1);
        outcome
    };
    assert_eq!(
        apply_now(&original.expected, SourceCheckResponse::Unavailable).unwrap(),
        CompanyCheckStatus::Unavailable
    );
    let (_, earlier) = fixture.read(&fixture.original, fixture.receipt);
    let stale = BeforeSourceEffect::observe(&fixture.pair);
    let before = fixture.store();
    assert!(fixture.read(&fixture.original, fixture.receipt).1 == earlier);
    assert!(
        stale.current(),
        "the exact passive reread must leave the witness current"
    );
    assert_eq!(
        apply_now(&earlier.expected, SourceCheckResponse::Unavailable).unwrap(),
        CompanyCheckStatus::Unavailable
    );
    let after_same_status = fixture.store();
    assert_ne!(
        after_same_status[0], before[0],
        "the equal disposition made a real durable commit"
    );
    assert!(fixture.read(&fixture.original, fixture.receipt).1 == earlier);
    assert!(
        fixture
            .apply(
                &company,
                &earlier.expected,
                SourceCheckResponse::WrongPublisher,
                &|cut| stale.at(cut)
            )
            .is_err()
    );
    assert_eq!(stale.admissions.get(), 0);
    assert_eq!(fixture.store(), after_same_status);

    let stale = BeforeSourceEffect::observe(&fixture.pair);
    assert_eq!(
        apply_now(&earlier.expected, SourceCheckResponse::WrongPublisher).unwrap(),
        CompanyCheckStatus::WrongPublisher
    );
    let (_, intervening) = fixture.read(&fixture.original, fixture.receipt);
    assert_eq!(
        apply_now(&intervening.expected, SourceCheckResponse::Unavailable).unwrap(),
        CompanyCheckStatus::WrongPublisher
    );
    let (_, held) = fixture.read(&fixture.original, fixture.receipt);
    assert!(held == intervening);
    assert_eq!(
        apply_now(
            &held.expected,
            SourceCheckResponse::Page(original.current.clone())
        )
        .unwrap(),
        CompanyCheckStatus::Unchanged
    );
    let (_, restored) = fixture.read(&fixture.original, fixture.receipt);
    assert_eq!(
        apply_now(&restored.expected, SourceCheckResponse::Unavailable).unwrap(),
        CompanyCheckStatus::Unavailable
    );
    let after_round_trip = fixture.store();
    assert!(fixture.read(&fixture.original, fixture.receipt).1 == earlier);
    assert!(
        fixture
            .apply(
                &company,
                &earlier.expected,
                SourceCheckResponse::WrongPublisher,
                &|cut| stale.at(cut)
            )
            .is_err()
    );
    assert_eq!(stale.admissions.get(), 0);
    assert_eq!(fixture.store(), after_round_trip);
    println!("\nKAREERO_COMPANY_SHELF_CHECK source same=1 roundtrip=1");
}

mod processes;

#[test]
fn only_the_current_detail_can_update_the_original_official_page() {
    let address = "https://alder.example/works?lang=it&page=2#careers";
    let final_address = "https://alder.example/published-works";
    let registration = "Trade register: Synthetic 47";
    let Some(fixture) =
        OriginalSourceFixture::install_page(address, final_address, Some(registration))
    else {
        return;
    };
    // The durable projection accepts this attributed legacy page, but the
    // narrower public-page policy must refuse its unsupported query field.
    let unsafe_address = "https://other-alder.example/works?token=synthetic";
    install_namesake(&fixture, unsafe_address);
    let issuer = FirstApplicantAuthority::new(fixture.config.clone());
    let (_, prior) = fixture.read(&fixture.original, fixture.receipt);
    let saved = fixture.store();
    crate::saved_goal_entries::Entries::verify_official_page(
        &fixture.location,
        &issuer,
        fixture.original.goal(),
        (address, final_address, unsafe_address),
        (REASON, &prior.current),
        registration,
        || assert_eq!(fixture.store(), saved),
    );
    let (_, detail) = fixture.read(&fixture.original, fixture.receipt);
    assert_ne!(saved, fixture.store());
    assert_eq!(detail.check_status, CompanyCheckStatus::Unchanged);
    assert_eq!(detail.reason, REASON);
    assert!(detail.current == detail.original && detail.history.is_empty());
    assert!(detail.current.channel.is_some());
    println!("\nKAREERO_COMPANY_SHELF_CHECK source named=1 withdrawn=1");
}

fn install_namesake(fixture: &OriginalSourceFixture, unsafe_address: &str) {
    let mut namesake = input(&fixture.initial, fixture.original.goal());
    namesake.observation.source_proof = PROOF.replace("alder.example", "other-alder.example");
    namesake.observation.source_url = unsafe_address.into();
    namesake.observation.final_url = "https://other-alder.example/works".into();
    namesake.observation.channel = None;
    let namesake = namesake.freeze().unwrap();
    let namesake_receipt = submit_follow(&fixture.config, &fixture.location, &namesake).unwrap();
    assert_eq!(namesake_receipt.outcome, FollowOutcome::Saved);
    assert_ne!(namesake_receipt.company, fixture.receipt.company);
}

#[test]
fn only_the_selected_company_can_be_excluded_and_restored_under_the_original_goal() {
    let source = "https://alder.example/works";
    let Some(fixture) =
        OriginalSourceFixture::install_page(source, source, Some("Trade register: Synthetic 47"))
    else {
        return;
    };
    install_namesake(&fixture, "https://other-alder.example/works");
    let issuer = FirstApplicantAuthority::new(fixture.config.clone());
    let saved = fixture.store();
    let control = fixture.config.join("applicant-enrollment");
    let owner = control.join("employer-exclusions.owner");
    let original = fs::read(&owner).unwrap();
    crate::saved_goal_entries::Entries::prove_original_employer_choice(
        &fixture.location,
        &issuer,
        fixture.original.goal(),
        REASON,
        || {
            assert_eq!(fixture.store(), saved);
            assert_eq!(fs::read(&owner).unwrap(), original);
            assert!(!control.join("employer-exclusions.spent").exists());
            assert!(!control.join("employer-exclusions.requests").exists());
        },
    );
    assert!(control.join("employer-exclusions.spent").is_file());
    assert!(control.join("employer-exclusions.requests").is_file());
    let (_, detail) = fixture.read(&fixture.original, fixture.receipt);
    assert_eq!(detail.reason, REASON);
    assert_eq!(detail.check_status, CompanyCheckStatus::WrongPublisher);
    println!("KAREERO_EMPLOYER_STORE_CHECK selected=1 withdrawn=1 restored=1 remaining=1");
}
