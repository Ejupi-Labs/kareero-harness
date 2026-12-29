//! The disposable native observer uses the same request owner as the commands.
use super::ordinary::require_disposable_publication_account;
use crate::{
    campaign_materials_commands::inspection::{Offers, inspect_request},
    saved_cv_inspection::contract::{ReservationResult, sha256},
    saved_goal_entries::{Caller, Entries},
};
use serde_json::{Value, json};
use std::{
    io::{self, BufRead, Read, Write},
    path::Path,
    sync::Arc,
};
use uuid::Uuid;

fn pause(point: &str, binding: Option<&Value>) {
    let digest = binding
        .map(|value| {
            let binding: crate::saved_cv_inspection::contract::SavedBinding =
                serde_json::from_value(value.clone()).unwrap();
            sha256(&serde_json::to_vec(&binding).unwrap())
        })
        .unwrap_or_else(|| "-".to_owned());
    pause_digest(point, &digest);
}

fn pause_digest(point: &str, digest: &str) {
    let mut output = io::stdout().lock();
    writeln!(output, "INSPECTION {point} {digest}").unwrap();
    output.flush().unwrap();
    drop(output);
    let mut reply = String::new();
    io::stdin().lock().take(18).read_line(&mut reply).unwrap();
    assert_eq!(reply, "continue\n");
    require_disposable_publication_account().unwrap();
}

fn request(
    root: &Path,
    entries: &Arc<Entries>,
    offers: &Arc<Offers>,
    setup: bool,
    input: Value,
    expected: &str,
) -> Value {
    let reply = tauri::async_runtime::block_on(inspect_request(
        root.to_path_buf(),
        "main",
        entries,
        offers,
        setup,
        &input,
    ));
    let value = serde_json::to_value(reply).unwrap();
    assert_eq!(value["state"], expected);
    value
}

// ExportReceipt.binding identifies the editable draft, not the saved file.
// Compare the full replies returned by the two ordinary read-only paths.
fn verify_history_receipt(
    goal: &str,
    receipt: &Value,
    history: &Value,
    check_receipt: impl FnOnce(Value) -> Value,
) {
    let checked = check_receipt(json!({"kind":"draft_receipt","goalId":goal,"receipt":receipt}));
    assert!(
        history["binding"]["fileVersionId"].is_string()
            && history["binding"]["opportunity"].is_object()
            && &checked == history,
        "History and the original receipt must identify the same saved file"
    );
}

fn observe_recovery<T>(
    mode: &str,
    ordinary: impl FnOnce(&str) -> Value,
    diagnostic: impl FnOnce() -> T,
) -> (Value, T) {
    let expected = match mode {
        "cold" => "reserved",
        "empty" => "uninspected",
        "lock-without-proof" | "unresolved" => "unconfirmed",
        _ => panic!("unsupported inspection recovery case"),
    };
    let observed = ordinary(expected);
    let reason = observed["reason"].as_str();
    assert!(
        observed["state"] == expected
            && observed.as_object().is_some_and(|fields| fields.len() == 2)
            && match mode {
                "unresolved" => matches!(
                    reason,
                    Some(
                        "inspection_unavailable"
                            | "workspace_unavailable"
                            | "original_save_unavailable"
                    )
                ),
                "lock-without-proof" => reason == Some("inspection_unavailable"),
                _ => observed["binding"].is_object(),
            },
        "ordinary Check did not prove the expected recovery state"
    );
    (observed, diagnostic())
}

// Use only verified body positions in the disposable document. The test
// deliberately changes the roles, never the source text or its order.
fn passage_positions(paragraphs: &Value) -> (Value, Value) {
    let choices: Vec<_> = paragraphs
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .filter_map(|(index, paragraph)| {
            (paragraph["style"] == "body"
                && matches!(
                    paragraph["source"]["kind"].as_str(),
                    Some("fact" | "narrative")
                )
                && !paragraph["text"].as_str()?.trim().is_empty())
            .then_some(index + 1)
        })
        .collect();
    let first = *choices.first().expect("a name passage");
    let last = *choices.last().expect("another contact passage");
    assert!(first < last);
    (
        json!({"name":first,"contact":[first],"essential":[first]}),
        json!({"name":first,"contact":[last],"essential":[first,last]}),
    )
}

fn exercise_passages(root: &Path, goal: &str, receipts: &[Value], cold: bool) {
    use crate::campaign_materials_commands::inspection::passage_actions;
    let entries = Arc::new(Entries::default());
    let offers = Arc::new(Offers::default());
    let caller = Caller {
        window: "main".into(),
        profile: root.to_owned(),
    };
    let open = || {
        entries
            .accept_goal(
                &caller,
                entries.begin_open().unwrap(),
                Uuid::parse_str(goal).unwrap(),
            )
            .unwrap()
    };
    open();
    let history = |index: usize| {
        json!({"kind":"history", "goalId":goal,
        "operation":receipts[index]["revision"], "document":receipts[index]["document"]})
    };
    let original = history(0);
    let sibling = history(2);
    let receipt = json!({"kind":"draft_receipt","goalId":goal,"receipt":receipts[0]});
    let run = |action: &str,
               reference: &Value,
               operation: Option<&Value>,
               positions: Option<&Value>,
               expected: &str| {
        let mut input = json!({"action":action,"reference":reference});
        if let Some(operation) = operation {
            input["operationId"] = operation.clone();
        }
        if let Some(positions) = positions {
            input["positions"] = positions.clone();
        }
        let reply = tauri::async_runtime::block_on(passage_actions::request(
            root.to_owned(),
            "main",
            &entries,
            &offers,
            &input,
        ));
        let value = serde_json::to_value(reply).unwrap();
        assert_eq!(value["state"], expected, "passage action {action}");
        value
    };
    let uninspected = || {
        request(
            root,
            &entries,
            &offers,
            false,
            original.clone(),
            "uninspected",
        )
    };
    let binding = uninspected()["binding"].clone();
    let returned = run("read", &original, None, None, "read");
    assert_eq!(returned["binding"], binding);
    assert_eq!(run("read", &receipt, None, None, "read"), returned);
    let (first, changed) = passage_positions(&returned["paragraphs"]);
    let peer = run("read", &sibling, None, None, "read");
    assert_ne!(peer["binding"]["fileVersionId"], binding["fileVersionId"]);
    assert_eq!(peer["binding"]["contentDigest"], binding["contentDigest"]);
    assert_eq!(peer["confirmation"], Value::Null);
    let read_exact = |operation: &Value| {
        let exact = run("check", &original, Some(operation), None, "checked");
        assert_eq!(exact["binding"], binding);
        assert_eq!(exact["paragraphs"], returned["paragraphs"]);
        assert_eq!(exact["confirmation"]["operation"], *operation);
        run("check", &sibling, Some(operation), None, "unconfirmed");
        exact["confirmation"].clone()
    };
    if cold {
        let latest = &returned["confirmation"];
        assert_eq!(latest["revision"], 2);
        assert_eq!(latest["positions"], changed);
        assert_eq!(read_exact(&latest["operation"]), *latest);
        let earlier = read_exact(&latest["predecessor"]);
        assert_eq!(earlier["revision"], 1);
        assert_eq!(earlier["positions"], first);
        assert_eq!(earlier["predecessor"], Value::Null);
        assert_eq!(uninspected()["binding"], binding);
        pause("passages-reopened", Some(&binding));
    } else {
        assert_eq!(returned["confirmation"], Value::Null);
        let prepare = |previous: &Value| {
            let prepared = run("prepare", &original, None, None, "prepared");
            assert_eq!(prepared["binding"], binding);
            assert_eq!(prepared["paragraphs"], returned["paragraphs"]);
            assert_eq!(prepared["previous"], *previous);
            prepared["operationId"].clone()
        };
        let empty = Value::Null;
        let cancel = prepare(&empty);
        run("cancel", &original, Some(&cancel), None, "cancelled");
        run(
            "confirm",
            &original,
            Some(&cancel),
            Some(&first),
            "unconfirmed",
        );
        let retired = prepare(&empty);
        open();
        run(
            "confirm",
            &original,
            Some(&retired),
            Some(&first),
            "unconfirmed",
        );
        let invalid = prepare(&empty);
        let title = json!({"name":1,"contact":[1],"essential":[1]});
        assert_eq!(returned["paragraphs"][0]["style"], "title");
        run(
            "confirm",
            &original,
            Some(&invalid),
            Some(&title),
            "unconfirmed",
        );
        assert_eq!(run("read", &original, None, None, "read"), returned);

        let superseded = prepare(&empty);
        let id = prepare(&empty);
        run(
            "confirm",
            &original,
            Some(&superseded),
            Some(&first),
            "unconfirmed",
        );
        run("confirm", &sibling, Some(&id), Some(&first), "unconfirmed");
        run("confirm", &receipt, Some(&id), Some(&first), "unconfirmed");
        // Discard the first result and recover the exact operation without
        // asking the caller to choose those roles, or to save, a second time.
        drop(run(
            "confirm",
            &original,
            Some(&id),
            Some(&first),
            "confirmed",
        ));
        let confirmed = read_exact(&id);
        assert_eq!(confirmed["positions"], first);
        assert_eq!(confirmed["revision"], 1);
        assert!(confirmed["confirmedAtMs"].as_i64().unwrap() > 0);
        run(
            "confirm",
            &original,
            Some(&id),
            Some(&changed),
            "unconfirmed",
        );
        assert_eq!(uninspected()["binding"], binding);
        pause("passages-confirmed", Some(&binding));

        let replacement = prepare(&confirmed);
        let changed_read = run(
            "confirm",
            &original,
            Some(&replacement),
            Some(&changed),
            "confirmed",
        );
        let current = &changed_read["confirmation"];
        assert_eq!(current["positions"], changed);
        assert_eq!(current["revision"], 2);
        assert_eq!(current["operation"], replacement);
        assert_eq!(current["predecessor"], id);
        assert_eq!(read_exact(&id), confirmed);
        assert_eq!(read_exact(&replacement), *current);
        assert_eq!(
            run("read", &receipt, None, None, "read")["confirmation"],
            *current
        );
        assert_eq!(run("read", &sibling, None, None, "read"), peer);
        assert_eq!(uninspected()["binding"], binding);
        pause("passages-corrected", Some(&binding));
    }
    entries.teardown("main");
}

thread_local! {
    static MATERIALS_TERMINAL: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

fn watch_materials(
    point: &str,
    pause_label: &str,
    reservation: Option<&crate::saved_cv_inspection::contract::AdmissionReservation>,
) {
    assert!(reservation.is_none());
    match point {
        "BEGIN" => {
            assert!(MATERIALS_TERMINAL.get().is_none());
            pause(pause_label, None);
        }
        "HELD" | "REFUSED" => assert!(MATERIALS_TERMINAL.replace(Some(point == "HELD")).is_none()),
        _ => panic!("unexpected Materials boundary"),
    }
}

fn trace_bound_reservation(
    point: &str,
    reservation: &crate::saved_cv_inspection::contract::AdmissionReservation,
) {
    let digest = sha256(&serde_json::to_vec(reservation).unwrap());
    println!("RESERVATION PAYLOAD {point} {digest}");
    std::io::stdout().flush().unwrap();
    pause(
        point,
        Some(&serde_json::to_value(&reservation.request.binding).unwrap()),
    );
}

fn bound_ordinary_check(root: &Path, goal: &str, receipt: &Value, expected: &str) -> Value {
    let entries = Arc::new(Entries::default());
    let offers = Arc::new(Offers::default());
    let caller = Caller {
        window: "main".into(),
        profile: root.to_path_buf(),
    };
    let open = || {
        entries
            .accept_goal(
                &caller,
                entries.begin_open().unwrap(),
                Uuid::parse_str(goal).unwrap(),
            )
            .unwrap();
    };
    open();
    let result = request(
        root,
        &entries,
        &offers,
        false,
        json!({"kind":"history", "goalId":goal,
               "operation":receipt["revision"], "document":receipt["document"]}),
        expected,
    );
    entries.teardown("main");
    open();
    verify_history_receipt(goal, receipt, &result, |input| {
        request(root, &entries, &offers, false, input, expected)
    });
    entries.teardown("main");
    result
}

#[cfg(target_arch = "aarch64")]
#[path = "ordinary_recorded_worker.rs"]
mod recorded_worker;

fn recorded_word_configuration() -> String {
    if std::env::var_os("KAREERO_CONTROLLED_RECORDED_WORD").is_some() {
        #[cfg(target_arch = "aarch64")]
        {
            return recorded_worker::Case::selected().open().configuration();
        }
        #[cfg(not(target_arch = "aarch64"))]
        panic!("controlled recorded Word needs the pinned ARM64 worker");
    }
    sha256(b"confirmed passages reservation configuration")
}

#[cfg(target_arch = "aarch64")]
fn controlled_recorded_case() -> bool {
    recorded_worker::Case::selected().flowing
}

#[cfg(target_arch = "aarch64")]
fn verify_saved_page_entries(
    root: &Path,
    history: &crate::campaign_materials::draft_order::saved_binding::Lookup,
    receipt: &Value,
    goal: &str,
    reservation: &crate::saved_cv_inspection::contract::AdmissionReservation,
) {
    use super::ordinary::inspection::passages::{SavedPages, read_selected_page};
    use crate::{
        campaign_materials::draft_order::saved_binding::Lookup,
        saved_cv_inspection::native_custody::LaunchConfiguration,
    };
    use base64::{Engine as _, engine::general_purpose::STANDARD};

    let selected = Lookup::parse(
        "main",
        &json!({"kind":"draft_receipt","goalId":goal,"receipt":receipt}),
    )
    .unwrap();
    let worker = recorded_worker::Case::selected().open();
    let expected = worker.configuration();
    let verify = || worker.verified().is_some_and(|hash| hash == expected);
    let configuration = LaunchConfiguration::for_controlled_configuration(&expected, &verify);
    let mut from_receipt = None;
    let direct = json!({"kind":"draft_receipt","goalId":goal,"receipt":receipt});
    let earlier = json!({"kind":"history","goalId":goal,
        "operation":receipt["revision"],"document":receipt["document"]});
    let binding = &reservation.request.binding;
    let digest = sha256(&serde_json::to_vec(reservation).unwrap());
    for (entry, reference, crossed) in
        [(&selected, &direct, &earlier), (history, &earlier, &direct)]
    {
        let pages = SavedPages::open(
            root,
            entry,
            &reservation.request.binding,
            &configuration,
            &|| true,
        )
        .expect("exact recorded pages");
        let (original, text, verified) = pages.metadata(&|| true).unwrap();
        assert_eq!(original, reservation);
        assert!(text.matches && verified.coverage_complete && verified.text_matches);
        assert_eq!(text.attempt_id, original.attempt_id);
        assert_eq!(verified.key.attempt_id, original.attempt_id);
        assert_eq!(verified.pages.len() > 1, controlled_recorded_case());
        let exact = (text.clone(), verified.clone());
        if let Some(first) = &from_receipt {
            assert_eq!(first, &exact);
        } else {
            from_receipt = Some(exact);
        }
        let mut other = verified.pages[0].key.clone();
        other.text_digest = sha256(b"crossed selected page");
        assert!(pages.page(&other, &configuration, &|| true).is_err());
        assert!(
            pages
                .page(&verified.pages[0].key, &configuration, &|| false)
                .is_err()
        );
        let query = |message: &Value, current: &dyn Fn() -> bool| {
            read_selected_page(root, entry, message, &configuration, current)
        };
        let request = json!({"kind":"metadata","reference":reference,"binding":binding});
        let metadata = query(&request, &|| true).expect("cold receipt metadata");
        assert_eq!(
            metadata,
            json!({"reference":reference,"binding":binding,
                "request":reservation.request,"attemptId":reservation.attempt_id,
                "requestedConfiguration":reservation.requested_configuration,
                "reservationDigest":digest,"textEvidence":text,"pages":verified})
        );
        let view = worker.installed.as_ref().map(|_| {
            let other = sha256(b"a different verified tool configuration");
            let crossed = LaunchConfiguration::for_controlled_configuration(&other, &|| true);
            assert!(SavedPages::open(root, entry, binding, &crossed, &|| true).is_err());
            let view = recorded_worker::View::check(root, goal, reference, binding, &digest);
            assert_eq!(view.read(&request).as_ref(), Some(&metadata));
            view
        });
        let mut unexpected = request.clone();
        unexpected["path"] = json!("not-an-input");
        assert!(query(&unexpected, &|| true).is_none());
        let mut replacement = request.clone();
        replacement["reference"] = crossed.clone();
        assert!(query(&replacement, &|| true).is_none());
        let mut different = request.clone();
        different["binding"]["contentDigest"] = json!(sha256(b"another document"));
        assert!(query(&different, &|| true).is_none());
        assert!(query(&request, &|| false).is_none());
        for page in &verified.pages {
            let read = json!({"kind":"page","reference":reference,"binding":binding,
                "reservationDigest":digest,"evidence":verified.key,"page":page.key});
            let mut changed = read.clone();
            changed["page"]["ordinal"] = json!(0);
            assert!(query(&changed, &|| true).is_none());
            let mut foreign = read.clone();
            foreign["reference"] = crossed.clone();
            assert!(query(&foreign, &|| true).is_none());
            let mut stale = read.clone();
            stale["reservationDigest"] = json!(sha256(b"another claim"));
            assert!(query(&stale, &|| true).is_none());
            let mut other_result = read.clone();
            other_result["evidence"]["pageSetDigest"] = json!(sha256(b"another set"));
            assert!(query(&other_result, &|| true).is_none());
            let visible = query(&read, &|| true).expect("verified selected page");
            if let Some(view) = &view {
                assert_eq!(view.read(&read).as_ref(), Some(&visible));
            }
            let display = &visible["page"];
            let data = display["imageData"].as_str().unwrap();
            let image = STANDARD
                .decode(data.strip_prefix("data:image/png;base64,").unwrap())
                .unwrap();
            let ordered = display["text"].as_str().unwrap();
            assert!(!image.is_empty() && !ordered.trim().is_empty());
            assert_eq!(sha256(&image), page.key.image_digest);
            assert_eq!(sha256(ordered.as_bytes()), page.key.text_digest);
            assert_eq!(
                visible,
                json!({"reference":reference,"binding":binding,
                "reservationDigest":digest, "page":{"key":page.key,"width":page.width,
                "height":page.height,"evidence":verified.key,"imageData":data,"text":ordered}})
            );
        }
        if let Some(view) = view {
            assert!(view.read(&replacement).is_none());
            view.close(&request);
            assert!(verify());
        }
    }
}

#[cfg(target_arch = "aarch64")]
fn exercise_recorded_render(
    pending: &super::ordinary::inspection::Record,
    reservation: &crate::saved_cv_inspection::contract::AdmissionReservation,
    root: &Path,
    original: &crate::campaign_materials::draft_order::saved_binding::Lookup,
    mode: &str,
) {
    use super::{
        Unconfirmed,
        ordinary::inspection::{
            Consent,
            passages::{claim_confirmed_launch, publish_installed_original},
        },
    };
    use crate::saved_cv_inspection::{
        controlled_render::{Artifacts, Observation, RecordedRendering},
        native_custody::LaunchConfiguration,
    };
    use std::{
        cell::{Cell, RefCell},
        sync::atomic::AtomicBool,
    };

    let multipage = controlled_recorded_case();
    use std::{
        fs,
        os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt},
    };
    struct Active<'a>(&'a Cell<bool>);
    impl Consent for Active<'_> {
        fn current(&self) -> bool {
            self.0.get()
        }

        fn reserve(
            &self,
            write: &mut dyn FnMut() -> Result<(), Unconfirmed>,
        ) -> Result<(), Unconfirmed> {
            write()
        }
    }

    let binding = &reservation.request.binding;
    let launches = Cell::new(0);
    let handoffs = Cell::new(0);
    let publications = Cell::new(0);
    let cut = Cell::new(false);
    let active = Cell::new(true);
    let first_font = RefCell::new(None::<std::path::PathBuf>);
    let observe = |directory: &Path, event: Observation<'_>| {
        match event {
            Observation::InstalledHandoff {
                text,
                pages,
                attempt,
                retained,
            } => {
                assert_eq!(launches.get(), 1);
                assert_eq!(handoffs.replace(1), 0);
                assert!(
                    active.get() && text.matches && pages.text_matches && pages.coverage_complete
                );
                assert!(!pages.pages.is_empty() && (pages.pages.len() > 1) == multipage);
                for ordinal in 1..=pages.pages.len().try_into().unwrap() {
                    let (image, ordered_text) = retained
                        .page(attempt, binding, pages, ordinal)
                        .expect("verified installed page");
                    assert!(!image.is_empty() && !ordered_text.trim().is_empty());
                }
            }
            Observation::InstalledPublished => {
                assert!(active.get());
                assert_eq!(handoffs.get(), 1);
                assert_eq!(publications.replace(1), 0);
                assert_eq!(fs::read_dir(directory).unwrap().count(), 0);
            }
            Observation::BeforeWrite { leaf, .. }
                if mode == "launch-controlled-replace"
                    && leaf.starts_with("fonts/")
                    && !cut.replace(true) =>
            {
                let staged = directory.join("saved.docx");
                let retired = directory.join("retired-original.docx");
                std::fs::rename(&staged, &retired).unwrap();
                std::fs::copy(&retired, &staged).unwrap();
                std::fs::remove_file(retired).unwrap();
            }
            Observation::BeforeWrite { leaf, .. }
                if mode == "launch-controlled-font-config"
                    && leaf.starts_with("fonts/")
                    && !cut.replace(true) =>
            {
                std::fs::write(directory.join("fonts.conf"), b"replacement configuration").unwrap();
            }
            Observation::BeforeWrite { leaf, .. }
                if mode == "launch-controlled-font" && leaf.starts_with("fonts/") =>
            {
                let previous = first_font.borrow_mut().replace(directory.join(leaf));
                if let Some(staged) = previous {
                    let retired = directory.join("retired-original-font");
                    std::fs::rename(&staged, &retired).unwrap();
                    std::fs::copy(&retired, &staged).unwrap();
                    std::fs::remove_file(retired).unwrap();
                    cut.set(true);
                }
            }
            Observation::BeforeStagePublication {
                stage: crate::contract::Stage::PagesReady,
                ..
            } if mode == "launch-controlled-revoke" => {
                cut.set(true);
                active.set(false);
            }
            _ => {}
        }
        if let Observation::WorkerRunning {
            label: "writer", ..
        } = event
        {
            launches.set(launches.get() + 1);
        }
    };
    let case = recorded_worker::Case::selected();
    let trace = |point: &str| trace_bound_reservation(point, reservation);
    let consent = Active(&active);
    let result = if case.profile == recorded_worker::Profile::Installed {
        require_disposable_publication_account().expect("private disposable account");
        publish_installed_original(
            root,
            original,
            pending,
            &consent,
            &AtomicBool::new(false),
            &trace,
            &observe,
        )
    } else {
        let worker = case.open();
        let recheck = || {
            worker
                .verified()
                .is_some_and(|hash| hash == reservation.requested_configuration)
        };
        assert!(recheck());
        let configuration = LaunchConfiguration::for_controlled_configuration(
            &reservation.requested_configuration,
            &recheck,
        );
        let permit =
            claim_confirmed_launch(root, original, pending, &configuration, &consent, &trace)
                .ok()
                .unwrap();
        assert!(permit.installed().is_none());
        let private = || {
            tempfile::Builder::new()
                .permissions(fs::Permissions::from_mode(0o700))
                .tempdir()
                .expect("private disposable Word staging")
        };
        let isolated = private();
        let storage = private();
        let staging = fs::File::open(storage.path()).unwrap();
        assert_eq!(
            staging.metadata().unwrap().dev(),
            fs::metadata(root).unwrap().dev()
        );
        let name = storage.path().join("attempt");
        fs::DirBuilder::new().mode(0o700).create(&name).unwrap();
        let attempt = fs::File::open(&name).unwrap();
        attempt.sync_all().unwrap();
        staging.sync_all().unwrap();
        let artifacts = Artifacts {
            root: isolated.path(),
        };
        let expected = permit.reservation().continuation().unwrap();
        let passages = permit.controlled_passages().ok().unwrap();
        let source = permit.controlled_source(root, original).ok().unwrap();
        let renderer = RecordedRendering {
            staging_directory: &staging,
            attempt_directory: &attempt,
            artifacts: &artifacts,
            root,
            lookup: original,
            interrupted: &AtomicBool::new(false),
            current: &|| active.get(),
            observer: Some(&observe),
        };
        let input = source.controlled_input().unwrap();
        let binding = input.original.binding();
        let result = renderer.render(
            permit,
            &expected,
            input,
            &passages,
            Box::new(|text, pages, retained, fence| {
                handoffs.set(handoffs.get() + 1);
                fence()?;
                assert_eq!(launches.get(), 1);
                assert!(text.matches && pages.text_matches && pages.coverage_complete);
                assert!(if multipage {
                    pages.pages.len() > 1
                } else {
                    pages.pages.len() == 1
                });
                for ordinal in 1..=pages.pages.len().try_into().unwrap() {
                    let (image, ordered_text) = retained
                        .page(&attempt, binding, pages, ordinal)
                        .expect("verified page");
                    assert!(!image.is_empty() && !ordered_text.trim().is_empty());
                }
                fence()?;
                publications.set(publications.get() + 1);
                Ok(())
            }),
        );
        if result.is_ok() {
            assert!(!name.try_exists().unwrap());
            assert_eq!(fs::read_dir(storage.path()).unwrap().count(), 0);
            drop(attempt);
            drop(staging);
            storage.close().unwrap();
            isolated.close().unwrap();
        }
        result
    };
    if mode != "launch-controlled-render" {
        assert!(cut.get());
        assert_eq!(
            result.unwrap_err().reason,
            if matches!(
                mode,
                "launch-controlled-font" | "launch-controlled-font-config"
            ) {
                crate::contract::EndReason::EvidenceUnavailable
            } else {
                crate::contract::EndReason::CustodyUnconfirmed
            }
        );
        assert_eq!(handoffs.get(), 0);
        assert_eq!(publications.get(), 0);
        assert_eq!(
            launches.get(),
            u32::from(mode == "launch-controlled-revoke")
        );
        return;
    }
    assert!(result.unwrap().coverage_complete);
    assert_eq!(launches.get(), 1);
    assert_eq!(handoffs.get(), 1);
    assert_eq!(publications.get(), 1);
    println!("CONTROLLED RECORDED WORD COMPLETE");
}

fn exercise_bound_publication(
    root: &Path,
    original: &crate::campaign_materials::draft_order::saved_binding::Lookup,
    peer: &crate::campaign_materials::draft_order::saved_binding::Lookup,
    mode: &str,
    goal: &str,
    receipt: &Value,
) -> Option<crate::saved_cv_inspection::native_custody::SettledInspection> {
    use super::{
        Unconfirmed,
        ordinary::inspection::{
            Consent, check, check_bound_reservation,
            passages::{qualify_bound_publication, qualify_recorded_reservation},
        },
    };
    use crate::saved_cv_inspection::native_custody::SettledInspection;

    struct LiveConsent;
    impl Consent for LiveConsent {
        fn current(&self) -> bool {
            true
        }

        fn reserve(
            &self,
            write: &mut dyn FnMut() -> Result<(), Unconfirmed>,
        ) -> Result<(), Unconfirmed> {
            write()
        }
    }

    let journey = std::env::var("KAREERO_BOUND_JOURNEY").unwrap();
    let (operation, attempt) = match journey.as_str() {
        "campaign" => ("campaign-confirmed-first", "campaign-confirmed-attempt"),
        "panta" => ("panta-confirmed-first", "panta-confirmed-attempt"),
        _ => panic!("unsupported bound publication journey"),
    };
    let verify_claim =
        |reservation: &crate::saved_cv_inspection::contract::AdmissionReservation| {
            assert_eq!(reservation.request.operation_id, operation);
            assert_eq!(reservation.attempt_id, attempt);
            assert_eq!(
                reservation.requested_configuration,
                recorded_word_configuration()
            );
            assert!(reservation.first_snapshot && reservation.passage_commitment.is_some());
        };
    if mode == "bound-cold-recorded" {
        let public = bound_ordinary_check(root, goal, receipt, "recorded");
        let recorded = qualify_recorded_reservation(root, original).ok().unwrap();
        let SettledInspection::Recorded(proof) = &recorded else {
            panic!("the original has no recorded proof");
        };
        let reservation = proof.reservation();
        verify_claim(reservation);
        assert!(
            public == json!({"state": "recorded", "binding": &reservation.request.binding}),
            "ordinary recorded answer must expose only the original saved binding"
        );
        assert!(qualify_recorded_reservation(root, peer).is_err());
        trace_bound_reservation("cold-recorded", reservation);
        return Some(recorded);
    }

    let pending = check(root, original, &|| true).ok().unwrap();
    let reservation = pending.unpublished_reservation().unwrap();
    verify_claim(&reservation);
    assert_eq!(pending.binding, reservation.request.binding);
    let continuation = reservation.continuation().unwrap();
    assert!(check_bound_reservation(root, peer, &continuation, &|| true).is_err());
    trace_bound_reservation("publication-current", &reservation);

    if mode == "bound-publication-contender" {
        let refused =
            qualify_bound_publication(root, original, &continuation, &LiveConsent, &|_, _| {
                panic!("competing claimant reached the publication boundary")
            });
        assert_eq!(refused, ReservationResult::Refused);
        pause("publication-refused", None);
        return None;
    }

    assert_eq!(mode, "bound-publication");
    let stages = [
        "publication-held",
        "publication-fenced",
        "publication-witnessed",
        "publication-claimed",
        "publication-completed",
        "publication-before-reply",
    ];
    let next = std::cell::Cell::new(0);
    let result = qualify_bound_publication(
        root,
        original,
        &continuation,
        &LiveConsent,
        &|point, held| {
            assert_eq!(stages.get(next.get()), Some(&point));
            assert!(
                held == &reservation,
                "publication changed the independently recovered claim"
            );
            next.set(next.get() + 1);
            trace_bound_reservation(point, held);
            if point == "publication-before-reply" {
                assert_eq!(
                    journey, "campaign",
                    "Panta producer must be interrupted before reply"
                );
            }
        },
    );
    assert_eq!(next.get(), stages.len());
    assert_eq!(result, ReservationResult::Confirmed);
    let recorded = qualify_recorded_reservation(root, original).ok().unwrap();
    assert!(matches!(&recorded, SettledInspection::Recorded(proof)
        if proof.reservation() == &reservation));
    trace_bound_reservation("publication-answered", &reservation);
    Some(recorded)
}

fn exercise_recorded_launch(
    root: &Path,
    original: &crate::campaign_materials::draft_order::saved_binding::Lookup,
    peer: &crate::campaign_materials::draft_order::saved_binding::Lookup,
    mode: &str,
    goal: &str,
    receipt: &Value,
) {
    use super::{
        Unconfirmed,
        ordinary::inspection::{
            Consent, check,
            passages::{claim_confirmed_launch, qualify_recorded_reservation},
        },
    };
    use crate::saved_cv_inspection::native_custody::{LaunchConfiguration, SettledInspection};

    struct LiveConsent;
    impl Consent for LiveConsent {
        fn current(&self) -> bool {
            true
        }

        fn reserve(
            &self,
            write: &mut dyn FnMut() -> Result<(), Unconfirmed>,
        ) -> Result<(), Unconfirmed> {
            write()
        }
    }

    let child = root.join("saved-cv-inspection");
    let names = [
        "saved-cv-inspection-custody.sqlite3",
        "saved-cv-inspection.json",
        "saved-cv-inspection-admission",
        "saved-cv-inspection-launch",
    ];
    let bytes = || {
        names.map(|name| match std::fs::read(child.join(name)) {
            Ok(raw) => Some(sha256(&raw)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => panic!("cannot read retained test evidence: {error}"),
        })
    };
    let before = bytes();
    assert!(check(root, peer, &|| true).is_err());
    if mode == "launch-cold-unresolved" {
        assert!(check(root, original, &|| true).is_err());
        assert_eq!(before, bytes());
        pause("launch-unresolved", None);
        return;
    }
    let pending = check(root, original, &|| true).ok().unwrap();
    let SettledInspection::Recorded(record) =
        qualify_recorded_reservation(root, original).ok().unwrap()
    else {
        panic!("missing exact recorded input");
    };
    let reservation = record.reservation();
    let expected_configuration = recorded_word_configuration();
    assert_eq!(reservation.requested_configuration, expected_configuration);
    assert_eq!(reservation.request.binding, pending.binding);
    assert_eq!(before, bytes());
    let configuration =
        LaunchConfiguration::for_controlled_configuration(&expected_configuration, &|| true);
    trace_bound_reservation("launch-current", reservation);
    if matches!(mode, "launch-cold" | "launch-controlled-pages") {
        assert!(record.is_launch_claimed());
        if mode == "launch-controlled-pages" {
            #[cfg(target_arch = "aarch64")]
            {
                controlled_recorded_case();
                verify_saved_page_entries(root, original, receipt, goal, reservation);
            }
            #[cfg(not(target_arch = "aarch64"))]
            panic!("controlled saved pages need the original ARM64 verifier");
        }
        assert_eq!(
            bound_ordinary_check(root, goal, receipt, "recorded"),
            json!({"state": "recorded", "binding": &reservation.request.binding})
        );
        assert!(
            claim_confirmed_launch(
                root,
                original,
                &pending,
                &configuration,
                &LiveConsent,
                &|_| panic!("a cold read cannot issue a permit"),
            )
            .is_err()
        );
        assert_eq!(before, bytes());
        trace_bound_reservation("launch-cold-claimed", reservation);
        return;
    }

    assert!(!record.is_launch_claimed());
    if mode == "launch-contender" {
        assert!(
            claim_confirmed_launch(
                root,
                original,
                &pending,
                &configuration,
                &LiveConsent,
                &|_| panic!("competing caller reached a claim boundary"),
            )
            .is_err()
        );
        trace_bound_reservation("launch-contender-refused", reservation);
        return;
    }

    #[cfg(target_arch = "aarch64")]
    if matches!(
        mode,
        "launch-controlled-render"
            | "launch-controlled-replace"
            | "launch-controlled-revoke"
            | "launch-controlled-font"
            | "launch-controlled-font-config"
    ) {
        exercise_recorded_render(&pending, reservation, root, original, mode);
        if mode == "launch-controlled-render" {
            let released = bytes();
            verify_saved_page_entries(root, original, receipt, goal, reservation);
            assert_eq!(bytes(), released);
        }
        let after = bytes();
        assert_ne!(before[0], after[0]);
        assert_eq!(before[1..3], after[1..3]);
        assert!(before[3].is_none() && after[3].is_some());
        let outcome = if mode == "launch-controlled-render" {
            "launch-controlled-rendered"
        } else {
            "launch-controlled-refused"
        };
        trace_bound_reservation(outcome, reservation);
        return;
    }
    assert_eq!(mode, "launch-winner");
    let wrong = LaunchConfiguration::for_controlled_configuration("malformed", &|| true);
    assert!(
        claim_confirmed_launch(root, original, &pending, &wrong, &LiveConsent, &|_| panic!(
            "wrong configuration reached the claim"
        ),)
        .is_err()
    );
    assert_eq!(before, bytes());
    let stages = [
        "launch-before-witness",
        "launch-witness-synchronized",
        "launch-before-ledger-commit",
        "launch-ledger-committed",
        "launch-released-before-reply",
    ];
    let next = std::cell::Cell::new(0);
    let permit = claim_confirmed_launch(
        root,
        original,
        &pending,
        &configuration,
        &LiveConsent,
        &|point| {
            assert_eq!(stages.get(next.get()), Some(&point));
            next.set(next.get() + 1);
            trace_bound_reservation(point, reservation);
        },
    )
    .ok()
    .unwrap();
    assert_eq!(next.get(), stages.len());
    permit
        .spend(|granted| {
            assert!(
                std::any::type_name_of_val(&granted).starts_with('&'),
                "consuming the permit must never export an owned reservation"
            );
            assert_eq!(granted, reservation);
        })
        .ok()
        .unwrap();
    let after = bytes();
    assert_ne!(before[0], after[0]);
    assert_eq!(before[1..3], after[1..3]);
    assert!(before[3].is_none() && after[3].is_some());
    let SettledInspection::Recorded(cold) =
        qualify_recorded_reservation(root, original).ok().unwrap()
    else {
        panic!("missing cold claim");
    };
    assert!(cold.is_launch_claimed() && cold.reservation() == reservation);
    assert_eq!(after, bytes());
    trace_bound_reservation("launch-permit-counted-without-a-process", reservation);
}

fn exercise_bound_reservation(
    root: &Path,
    original: &crate::campaign_materials::draft_order::saved_binding::Lookup,
    peer: &crate::campaign_materials::draft_order::saved_binding::Lookup,
    mode: &str,
    ordinary: Option<(&str, &Value)>,
) {
    use super::{
        Unconfirmed,
        ordinary::inspection::{Consent, check, check_bound_reservation, passages},
    };
    use crate::saved_cv_inspection::{
        contract::{AdmissionIntent, AdmissionRequest},
        native_custody::{PassagePositions, bound_reservation_actor::observing},
    };

    struct LiveConsent {
        withhold: bool,
    }

    impl Consent for LiveConsent {
        fn current(&self) -> bool {
            true
        }

        fn reserve(
            &self,
            write: &mut dyn FnMut() -> Result<(), Unconfirmed>,
        ) -> Result<(), Unconfirmed> {
            write()?;
            if self.withhold {
                Err(Unconfirmed)
            } else {
                Ok(())
            }
        }
    }

    let live = LiveConsent { withhold: false };
    let journey = ordinary.map(|_| {
        let journey = std::env::var("KAREERO_BOUND_JOURNEY").unwrap();
        assert!(matches!(journey.as_str(), "campaign" | "panta"));
        journey
    });
    let other = mode == "bound-contender";
    let (operation, attempt) = match (journey.as_deref(), other) {
        (Some("campaign"), false) => ("campaign-confirmed-first", "campaign-confirmed-attempt"),
        (Some("panta"), false) => ("panta-confirmed-first", "panta-confirmed-attempt"),
        (Some("campaign"), true) => ("campaign-other-first", "campaign-other-attempt"),
        (Some("panta"), true) => ("panta-other-first", "panta-other-attempt"),
        (None, false) => (
            "first-confirmed-passages-inspection",
            "first-confirmed-passages-attempt",
        ),
        _ => unreachable!("unsupported bound reservation actor"),
    };
    let configuration = recorded_word_configuration();
    let pause_current = |intent: &passages::FirstPassageReservation| {
        assert!(matches!(&intent.request.intent, AdmissionIntent::Start {}));
        let payload = (
            "bound-current-request-v1",
            &intent.request.operation_id,
            &intent.attempt_id,
            &intent.requested_configuration,
            &intent.request.binding,
        );
        pause_digest("current", &sha256(&serde_json::to_vec(&payload).unwrap()));
    };
    let inspect = |lookup| check(root, lookup, &|| true);
    let read = |lookup| passages::read(root, lookup, None, &|| true).ok().unwrap();
    let ledger = root.join("saved-cv-inspection/saved-cv-inspection-custody.sqlite3");
    let bytes = || std::fs::read(&ledger).unwrap();
    let confirmations = || {
        let db = rusqlite::Connection::open_with_flags(
            &ledger,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .unwrap();
        let mut records = db
            .prepare("SELECT payload,digest FROM inspection_passages ORDER BY ordinal")
            .unwrap();
        records
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
    };
    let recover = || {
        let before = bytes();
        let verified = inspect(original).ok().unwrap();
        let retained = verified.unpublished_reservation().unwrap();
        assert_eq!(retained.request.binding, verified.binding);
        assert_eq!(retained.request.operation_id, operation);
        assert_eq!(retained.attempt_id, attempt);
        assert_eq!(retained.requested_configuration, configuration);
        assert!(retained.first_snapshot && retained.passage_commitment.is_some());
        assert_eq!(
            inspect(original).ok().unwrap().unpublished_reservation(),
            Some(retained.clone())
        );
        assert!(inspect(peer).is_err());
        let exact = retained.continuation().unwrap();
        assert!(check_bound_reservation(root, original, &exact, &|| true).is_ok());
        assert!(check_bound_reservation(root, peer, &exact, &|| true).is_err());
        let mut crossed = exact.clone();
        crossed.requested_configuration = sha256(b"another configuration");
        assert!(check_bound_reservation(root, original, &crossed, &|| true).is_err());
        crossed = exact.clone();
        crossed.request.operation_id = "another-operation".into();
        assert!(check_bound_reservation(root, original, &crossed, &|| true).is_err());
        if journey.is_some() {
            crossed = exact;
            crossed.attempt_id = "another-attempt".into();
            assert!(check_bound_reservation(root, original, &crossed, &|| true).is_err());
        }
        assert_eq!(before, bytes());
        retained
    };
    if let Some((goal, receipt)) = ordinary
        && matches!(mode, "bound-cold-empty" | "bound-cold-reserved")
    {
        let before = bytes();
        let empty = mode == "bound-cold-empty";
        let public = bound_ordinary_check(
            root,
            goal,
            receipt,
            if empty { "uninspected" } else { "reserved" },
        );
        let rows = confirmations();
        assert_eq!(rows.len(), 3);
        if empty {
            let current = read(original);
            assert!(
                current.inspection.is_some() && current.record.unpublished_reservation().is_none()
            );
            assert_eq!(
                public["binding"],
                serde_json::to_value(&current.record.binding).unwrap()
            );
            assert_eq!(before, bytes());
            assert_eq!(rows, confirmations());
            pause("cold-uninspected", Some(&public["binding"]));
        } else {
            let retained = recover();
            assert_eq!(
                public["binding"],
                serde_json::to_value(&retained.request.binding).unwrap()
            );
            assert_eq!(before, bytes());
            assert_eq!(rows, confirmations());
            trace_bound_reservation("cold-reserved", &retained);
        }
        return;
    }

    if other {
        let current = read(original);
        assert!(current.inspection.is_some());
        let intent = passages::FirstPassageReservation {
            request: AdmissionRequest {
                operation_id: operation.into(),
                binding: current.record.binding.clone(),
                intent: AdmissionIntent::Start {},
            },
            attempt_id: attempt.into(),
            requested_configuration: configuration.clone(),
        };
        pause_current(&intent);
        assert_eq!(
            observing(
                |point, reservation| {
                    assert!(matches!(point, "BEGIN" | "HELD" | "REFUSED") && reservation.is_none());
                },
                || passages::reserve_confirmed(root, original, &current, intent, &live)
            ),
            ReservationResult::Refused,
        );
        pause("competing-refused", None);
        return;
    }

    if mode == "bound-cold" {
        let retained = recover();
        pause(
            "bound-reservation-cold",
            Some(&serde_json::to_value(retained.request.binding).unwrap()),
        );
        return;
    }
    if mode == "bound-cold-refused" {
        let before = bytes();
        assert!(inspect(original).is_err());
        assert_eq!(before, bytes());
        pause("bound-reservation-cold-refused", None);
        return;
    }

    let confirm = |lookup, ready: &passages::Reading, positions| {
        passages::save(
            root,
            lookup,
            &ready.offer(),
            Uuid::new_v4(),
            positions,
            &live,
        )
        .ok()
        .unwrap()
    };
    let positions = |reading: &passages::Reading| -> PassagePositions {
        let paragraphs = serde_json::to_value(&reading.matched.paragraphs).unwrap();
        serde_json::from_value(passage_positions(&paragraphs).0).unwrap()
    };
    let peer_initial = read(peer);
    let selected_peer = confirm(peer, &peer_initial, positions(&peer_initial));
    let initial = read(original);
    let choices = positions(&initial);
    let first = confirm(original, &initial, choices.clone());
    let stale = read(original);
    let second = confirm(original, &stale, choices);
    let current = read(original);
    let exact = current.inspection.as_ref().unwrap().commitment().unwrap();
    assert_eq!(
        first.confirmation.as_ref().unwrap().positions,
        second.confirmation.as_ref().unwrap().positions
    );
    assert_ne!(
        stale.inspection.as_ref().unwrap().commitment().unwrap(),
        exact
    );
    assert_eq!(current.confirmation, second.confirmation);
    assert_eq!(read(peer).confirmation, selected_peer.confirmation);
    if journey.is_some() {
        let sibling = selected_peer.confirmation.as_ref().unwrap();
        let original_first = first.confirmation.as_ref().unwrap();
        let original_latest = second.confirmation.as_ref().unwrap();
        assert_eq!(
            (
                sibling.revision,
                original_first.revision,
                original_latest.revision
            ),
            (1, 1, 2)
        );
        assert_eq!(original_latest.predecessor, Some(original_first.operation));
        assert_ne!(sibling.operation, original_first.operation);
        assert_ne!(sibling.operation, original_latest.operation);
        assert_eq!(stale.confirmation, first.confirmation);
    }

    let intent = || passages::FirstPassageReservation {
        request: AdmissionRequest {
            operation_id: operation.into(),
            binding: current.record.binding.clone(),
            intent: AdmissionIntent::Start {},
        },
        attempt_id: attempt.into(),
        requested_configuration: configuration.clone(),
    };
    let before = bytes();
    let ordered = confirmations();
    assert_eq!(ordered.len(), 3);
    if journey.is_some() {
        assert_eq!(stale.record.binding, current.record.binding);
        assert_ne!(
            peer_initial.record.binding.file_version_id,
            current.record.binding.file_version_id
        );
        assert_eq!(
            peer_initial.record.binding.content_digest,
            current.record.binding.content_digest
        );
        assert_eq!(
            peer_initial.record.binding.byte_length,
            current.record.binding.byte_length
        );
        assert!(!stale.record.seal.current());
        super::ordinary::inspection::released_read_tests::require_lost_seal(&stale.record.seal);
        let unchanged = || {
            assert!(current.record.seal.current());
            assert_eq!(before, bytes());
            assert_eq!(ordered, confirmations());
        };
        use crate::saved_cv_inspection::native_custody::bound_reservation_actor::Observer;
        let no_boundary: Observer =
            |_, _| panic!("unexpected boundary during early reservation refusal");
        unchanged();
        pause("confirmations-ready", None);
        unchanged();
        let stale_result = observing(no_boundary, || {
            passages::reserve_confirmed(root, original, &stale, intent(), &live)
        });
        assert_eq!(stale_result, ReservationResult::Refused);
        unchanged();
        pause("stale-refused", None);
        unchanged();
        let sibling_result = observing(no_boundary, || {
            passages::reserve_confirmed(root, peer, &current, intent(), &live)
        });
        assert_eq!(sibling_result, ReservationResult::Refused);
        unchanged();
        pause("sibling-refused", None);
        unchanged();
    } else {
        assert_eq!(
            passages::reserve_confirmed(root, original, &stale, intent(), &live),
            ReservationResult::Refused
        );
        assert_eq!(
            passages::reserve_confirmed(root, peer, &current, intent(), &live),
            ReservationResult::Refused
        );
        assert_eq!(before, bytes());
    }
    if let Some(journey) = journey.as_deref() {
        let intent = intent();
        let current = if mode == "bound-inspection-first" {
            use crate::saved_cv_inspection::native_custody::bound_reservation_actor::observing_stale;

            let earlier = stale.inspection.as_ref().unwrap().commitment().unwrap();
            assert_ne!(earlier, exact);
            let fresh = read(original);
            assert_eq!(fresh.record.binding, current.record.binding);
            assert_eq!(fresh.confirmation, current.confirmation);
            assert_eq!(
                fresh.inspection.as_ref().unwrap().commitment().unwrap(),
                exact
            );
            let stale_intent = passages::FirstPassageReservation {
                request: AdmissionRequest {
                    operation_id: format!("{journey}-stale-first"),
                    binding: fresh.record.binding.clone(),
                    intent: AdmissionIntent::Start {},
                },
                attempt_id: format!("{journey}-stale-attempt"),
                requested_configuration: configuration.clone(),
            };
            let refused = observing(
                |point, proposal| match point {
                    "BEGIN" | "HELD" => assert!(proposal.is_none()),
                    "stale-comparison-released" => pause(
                        point,
                        Some(&serde_json::to_value(&proposal.unwrap().request.binding).unwrap()),
                    ),
                    _ => panic!("unexpected stale comparison boundary"),
                },
                || {
                    observing_stale(
                        earlier,
                        |proposal, latest| {
                            let binding = &proposal.request.binding;
                            let request_digest = sha256(
                                &serde_json::to_vec(&(
                                    "bound-current-request-v1",
                                    &proposal.request.operation_id,
                                    &proposal.attempt_id,
                                    &proposal.requested_configuration,
                                    binding,
                                ))
                                .unwrap(),
                            );
                            let evidence = sha256(
                                &serde_json::to_vec(&(
                                    "bound-stale-comparison-v1",
                                    request_digest,
                                    proposal.lock,
                                    proposal.passage_commitment.as_ref().unwrap(),
                                    latest,
                                ))
                                .unwrap(),
                            );
                            println!("RESERVATION STALE {evidence}");
                            std::io::stdout().flush().unwrap();
                            pause(
                                "stale-comparison-held",
                                Some(&serde_json::to_value(binding).unwrap()),
                            );
                        },
                        || passages::reserve_confirmed(root, original, &fresh, stale_intent, &live),
                    )
                },
            );
            assert_eq!(refused, ReservationResult::Refused);
            assert_eq!(ordered, confirmations());
            assert_eq!(before, bytes());
            let reopened = read(original);
            assert_eq!(reopened.record.binding, current.record.binding);
            assert_eq!(reopened.confirmation, current.confirmation);
            assert_eq!(
                reopened.inspection.as_ref().unwrap().commitment().unwrap(),
                exact
            );
            reopened
        } else {
            current
        };
        pause_current(&intent);
        let reserve = || passages::reserve_confirmed(root, original, &current, intent, &live);
        if mode == "bound-writer-first" {
            let result = observing(
                |point, reservation| watch_materials(point, "materials-begin", reservation),
                reserve,
            );
            assert_eq!(result, ReservationResult::Refused);
            assert_eq!(MATERIALS_TERMINAL.replace(None), Some(false));
            assert_eq!(before, bytes());
            assert_eq!(ordered, confirmations());
            pause("materials-refused", None);
            return;
        }
        assert_eq!(mode, "bound-inspection-first");
        let winner = observing(
            |point, reservation| match point {
                "BEGIN" | "HELD" => assert!(reservation.is_none()),
                "before-commit" | "after-commit" | "before-reply" => {
                    trace_bound_reservation(point, reservation.unwrap());
                    if point == "before-reply" {
                        assert_eq!(
                            std::env::var("KAREERO_BOUND_JOURNEY").unwrap(),
                            "campaign",
                            "Panta producer must be interrupted before reply"
                        );
                    }
                }
                _ => panic!("unexpected winner boundary"),
            },
            reserve,
        );
        assert_eq!(journey, "campaign");
        assert_eq!(winner, ReservationResult::Confirmed);
        let retained = recover();
        assert_eq!(retained.passage_commitment, Some(exact));
        assert_eq!(ordered, confirmations());
        pause(
            "answered",
            Some(&serde_json::to_value(&retained.request.binding).unwrap()),
        );
        return;
    }
    pause(
        "bound-reservation-prepared",
        Some(&serde_json::to_value(&current.record.binding).unwrap()),
    );

    let outcome = passages::reserve_confirmed(
        root,
        original,
        &current,
        intent(),
        &LiveConsent {
            withhold: mode == "bound-lost-reply",
        },
    );
    if mode == "bound-materials-busy" {
        assert_eq!(outcome, ReservationResult::Refused);
        assert_eq!(before, bytes());
        pause("bound-reservation-materials-refused", None);
        return;
    }
    assert_eq!(
        outcome,
        if mode == "bound-lost-reply" {
            ReservationResult::Uncertain
        } else {
            ReservationResult::Confirmed
        }
    );
    assert_eq!(ordered, confirmations());
    let retained = recover();
    assert_eq!(retained.passage_commitment, Some(exact));
    let durable = bytes();
    assert_eq!(
        passages::reserve_confirmed(root, original, &current, intent(), &live),
        ReservationResult::Refused
    );
    assert_eq!(durable, bytes());
    pause(
        "bound-reservation-retained",
        Some(&serde_json::to_value(retained.request.binding).unwrap()),
    );
}

fn after_confirmation(
    mode: &str,
    result: ReservationResult,
    withheld: impl FnOnce(),
    normal: impl FnOnce(),
) {
    assert_eq!(result, ReservationResult::Confirmed);
    match mode {
        "reserve-withheld" => withheld(),
        "reserve" | "reserve-recorded" => normal(),
        _ => panic!("unsupported first reservation producer"),
    }
}

#[test]
#[ignore = "requires the independently admitted disposable ordinary publication account"]
fn inspection_actor() {
    use super::ordinary::inspection::{Status, released_read_tests::measure};

    require_disposable_publication_account().unwrap();
    pause("ready", None);
    let root = dirs::data_local_dir()
        .unwrap()
        .join("com.ejupilabs.kareero");
    super::ordinary::inspection::exercise_held_publication_reads(&root).unwrap();
    let receipts: Vec<Value> =
        serde_json::from_reader(std::fs::File::open(root.join("test-receipts.json")).unwrap())
            .unwrap();
    assert_eq!(receipts.len(), 4);
    let goal = receipts[2]["binding"]["scope"]["context"]["selection"]["goalId"]
        .as_str()
        .unwrap();
    let goal_id = Uuid::parse_str(goal).unwrap();
    let entries = Arc::new(Entries::default());
    let offers = Arc::new(Offers::default());
    let caller = Caller {
        window: "main".into(),
        profile: root.clone(),
    };
    let open = || {
        entries
            .accept_goal(&caller, entries.begin_open().unwrap(), goal_id)
            .unwrap();
    };
    open();
    let history = |index: usize| {
        json!({"kind":"history", "goalId":goal,
        "operation": receipts[index]["revision"], "document": receipts[index]["document"]})
    };
    let selected = json!({"kind":"draft_receipt", "goalId":goal, "receipt":receipts[2]});
    let check = |reference: Value, expected: &str| {
        request(&root, &entries, &offers, false, reference, expected)
    };
    let setup = |action: &str, reference: &Value, id: Option<&Value>, expected: &str| {
        let mut input = json!({"action":action, "reference":reference});
        if let Some(id) = id {
            input["confirmationId"] = id.clone();
        }
        request(&root, &entries, &offers, true, input, expected)
    };
    let action = std::env::var("KAREERO_INSPECTION_CASE").unwrap();
    if action == "cold" {
        for (index, point) in [(2, "selected"), (0, "peer"), (1, "different")] {
            let read = || check(history(index), "uninspected");
            let reply = if index == 2 {
                measure(Status::Uninspected, read)
            } else {
                read()
            };
            pause(point, Some(&reply["binding"]));
        }
        check(history(3), "unconfirmed");
        pause("ordinary", None);
        setup("prepare", &history(2), None, "unconfirmed");
        pause("settled-preparation-refused", None);
    } else {
        assert!(matches!(action.as_str(), "campaign" | "panta"));
        let reply = measure(Status::SetupAvailable, || {
            check(selected.clone(), "setup_available")
        });
        pause("initial", Some(&reply["binding"]));
        check(history(3), "unconfirmed");
        pause("ordinary", None);
        let prepare = |point: &str| {
            let reply = setup("prepare", &selected, None, "prepared");
            pause(point, Some(&reply["binding"]));
            reply["confirmationId"].clone()
        };
        let first = prepare("prepare-cancel");
        setup("cancel", &selected, Some(&first), "cancelled");
        pause("cancelled", None);
        setup("confirm", &selected, Some(&first), "unconfirmed");
        pause("cancelled-refused", None);
        let second = prepare("prepare-withdraw");
        entries.teardown("main");
        pause("withdrawn", None);
        setup("confirm", &selected, Some(&second), "unconfirmed");
        pause("withdrawn-refused", None);
        open();
        let winner = prepare("prepare-winner");
        let reply = setup("confirm", &selected, Some(&winner), "setup_complete");
        if action == "campaign" {
            drop(reply);
            pause("settled-withheld", None);
        } else {
            pause("confirmed", Some(&reply["binding"]));
            setup("confirm", &selected, Some(&winner), "unconfirmed");
            pause("replay-refused", None);
        }
    }
    entries.teardown("main");
    println!("INSPECTION COMPLETE");
}

#[derive(Clone, Copy)]
enum FirstReservationCompletion {
    Recorded,
    Unpublished,
}

impl FirstReservationCompletion {
    fn for_mode(mode: &str) -> Self {
        match mode {
            "bound-publication" | "bound-cold-recorded" => Self::Recorded,
            _ => Self::Unpublished,
        }
    }
}

fn verify_reservation_completion(
    child: &Path,
    mode: FirstReservationCompletion,
    verify_recorded: impl FnOnce() -> bool,
) -> bool {
    match mode {
        FirstReservationCompletion::Recorded => verify_recorded(),
        FirstReservationCompletion::Unpublished => {
            ["saved-cv-inspection.json", "saved-cv-inspection-admission"]
                .iter()
                .all(|leaf| {
                    std::fs::symlink_metadata(child.join(leaf))
                        .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
                })
        }
    }
}

// Independently selected after the existing actor has settled ordinary setup.
// A cold observer starts a separate process and resolves the original again.
#[test]
#[ignore = "requires a disposed account with actual modern Saves and settled inspection setup"]
fn first_reservation_actor() {
    use super::ordinary::inspection::{check, qualify_first_reservation, read_first_reservation};
    use crate::{
        campaign_materials::draft_order::saved_binding::Lookup,
        saved_cv_inspection::contract::{
            AdmissionIntent, AdmissionRequest, AdmissionReservation, ReservationPhase, SavedBinding,
        },
    };
    use std::cell::RefCell;

    require_disposable_publication_account().unwrap();
    pause("ready", None);
    let root = dirs::data_local_dir()
        .unwrap()
        .join("com.ejupilabs.kareero");
    let receipts: Vec<Value> =
        serde_json::from_reader(std::fs::File::open(root.join("test-receipts.json")).unwrap())
            .unwrap();
    assert_eq!(receipts.len(), 4);
    let goal = receipts[0]["binding"]["scope"]["context"]["selection"]["goalId"]
        .as_str()
        .unwrap();
    if std::env::var_os("KAREERO_CONTROLLED_RECORDED_WORD").is_some() {
        let mode = std::env::var("KAREERO_INSPECTION_RESERVATION_CASE").unwrap();
        assert!(matches!(
            mode.as_str(),
            "bound-inspection-first"
                | "bound-contender"
                | "bound-cold-reserved"
                | "bound-publication"
                | "bound-publication-contender"
                | "bound-cold-recorded"
                | "launch-controlled-render"
                | "launch-controlled-replace"
                | "launch-controlled-revoke"
                | "launch-controlled-font"
                | "launch-controlled-font-config"
                | "launch-controlled-pages"
                | "launch-cold"
        ));
    }
    let reference = |index: usize, cold: bool| {
        let input = if cold {
            json!({"kind":"history", "goalId":goal,
                "operation":receipts[index]["revision"], "document":receipts[index]["document"]})
        } else {
            json!({"kind":"draft_receipt", "goalId":goal, "receipt":receipts[index]})
        };
        Lookup::parse("main", &input).unwrap()
    };
    let operation = "original-first-reservation";
    let configuration = sha256(b"disposable reservation configuration");
    let selected = reference(0, true);
    let peer = reference(2, false);
    let read = |lookup: &Lookup| read_first_reservation(&root, lookup, operation);
    let mode = std::env::var("KAREERO_INSPECTION_RESERVATION_CASE").unwrap();
    if matches!(
        mode.as_str(),
        "launch-winner"
            | "launch-contender"
            | "launch-cold"
            | "launch-cold-unresolved"
            | "launch-controlled-pages"
            | "launch-controlled-render"
            | "launch-controlled-replace"
            | "launch-controlled-revoke"
            | "launch-controlled-font"
            | "launch-controlled-font-config"
    ) {
        exercise_recorded_launch(&root, &selected, &peer, &mode, goal, &receipts[0]);
        println!("FIRST RESERVATION COMPLETE");
        return;
    }
    let proposal = |binding: &SavedBinding, lock| AdmissionReservation {
        request: AdmissionRequest {
            operation_id: operation.into(),
            binding: binding.clone(),
            intent: AdmissionIntent::Start {},
        },
        attempt_id: "original-first-attempt".into(),
        requested_configuration: configuration.clone(),
        store_witness: Uuid::new_v4(),
        first_snapshot: true,
        passage_commitment: None,
        lock,
    };
    let trace = |point: &str, reservation: &AdmissionReservation| {
        let digest = sha256(&serde_json::to_vec(reservation).unwrap());
        println!("RESERVATION PAYLOAD {point} {digest}");
        std::io::stdout().flush().unwrap();
    };
    let mut recorded = None;
    if matches!(
        mode.as_str(),
        "bound-publication" | "bound-publication-contender" | "bound-cold-recorded"
    ) {
        recorded = exercise_bound_publication(&root, &selected, &peer, &mode, goal, &receipts[0]);
    } else if matches!(
        mode.as_str(),
        "bound-writer-first"
            | "bound-inspection-first"
            | "bound-contender"
            | "bound-cold-empty"
            | "bound-cold-reserved"
    ) {
        exercise_bound_reservation(&root, &selected, &peer, &mode, Some((goal, &receipts[0])));
    } else if matches!(
        mode.as_str(),
        "bound-reserve"
            | "bound-lost-reply"
            | "bound-materials-busy"
            | "bound-cold"
            | "bound-cold-refused"
    ) {
        exercise_bound_reservation(&root, &selected, &peer, &mode, None);
    } else if matches!(
        mode.as_str(),
        "cold" | "empty" | "lock-without-proof" | "unresolved"
    ) {
        let (observed, custody) = observe_recovery(
            &mode,
            |expected| {
                // Start with ordinary History. The operation supplied here is
                // the saved Word revision, never an inspection operation ID.
                let entries = Arc::new(Entries::default());
                let offers = Arc::new(Offers::default());
                let caller = Caller {
                    window: "main".into(),
                    profile: root.clone(),
                };
                entries
                    .accept_goal(
                        &caller,
                        entries.begin_open().unwrap(),
                        Uuid::parse_str(goal).unwrap(),
                    )
                    .unwrap();
                let historical = |index: usize, expected: &str| {
                    request(
                        &root,
                        &entries,
                        &offers,
                        false,
                        json!({
                            "kind": "history", "goalId": goal, "operation": receipts[index]["revision"],
                            "document": receipts[index]["document"],
                        }),
                        expected,
                    )
                };
                let observed = historical(0, expected);
                if expected != "unconfirmed" {
                    verify_history_receipt(goal, &receipts[0], &observed, |input| {
                        request(&root, &entries, &offers, false, input, expected)
                    });
                }
                if mode == "cold" {
                    // Neither the equal-byte descendant nor the different file owns it.
                    for index in [2, 1] {
                        let refused = historical(index, "unconfirmed");
                        assert!(refused.get("binding").is_none());
                    }
                }
                observed
            },
            || read(&selected),
        );
        match mode.as_str() {
            "cold" => {
                let custody = custody.expect("cold original custody");
                let entry = custody.operation.expect("the committed operation");
                assert_eq!(custody.latest_for_binding, Some(entry.clone()));
                assert_eq!(entry.phase, ReservationPhase::Unpublished);
                assert!(
                    observed
                        == json!({"state": "reserved", "binding": &entry.reservation.request.binding})
                );
                assert_eq!(entry.reservation.request.operation_id, operation);
                assert_eq!(entry.reservation.attempt_id, "original-first-attempt");
                assert_eq!(entry.reservation.requested_configuration, configuration);
                assert!(entry.reservation.first_snapshot);
                assert_eq!(
                    read(&reference(0, false)).unwrap().operation,
                    Some(entry.clone())
                );
                let competitor = read(&peer).expect("competing saved version is still readable");
                assert_eq!(competitor.operation, Some(entry.clone()));
                assert_eq!(competitor.latest_for_binding, None);
                assert_eq!(competitor.store, custody.store);
                trace("reservation-cold", &entry.reservation);
                pause(
                    "reservation-cold",
                    Some(&serde_json::to_value(&entry.reservation.request.binding).unwrap()),
                );
            }
            "empty" => {
                let custody = custody.expect("readable unused private ledger");
                assert!(
                    custody.operation.is_none()
                        && custody.latest_for_binding.is_none()
                        && custody.store.is_none()
                );
                pause("reservation-empty", None);
            }
            "lock-without-proof" => {
                // In version two a complete lock with neither a confirmation
                // nor a reservation has no attributable owner, even privately.
                assert!(custody.is_none());
                pause("reservation-lock-without-proof", None);
            }
            "unresolved" => {
                assert!(
                    custody.is_none(),
                    "damaged or interrupted custody is unresolved"
                );
                pause("reservation-unresolved", None);
            }
            _ => unreachable!("recovery case was already selected"),
        }
    } else if mode == "choose-passages" {
        exercise_passages(&root, goal, &receipts, false);
    } else if mode == "refuse" || mode == "race-lose" {
        let lookup = if mode == "race-lose" {
            &peer
        } else {
            &selected
        };
        let result = qualify_first_reservation(
            &root,
            lookup,
            |proved, lock| {
                let mut reservation = proposal(proved, lock);
                reservation.request.operation_id = "competing-first-reservation".into();
                reservation.attempt_id = "competing-first-attempt".into();
                reservation
            },
            &|_| panic!("a contending reservation may not reach custody commit"),
        );
        assert_eq!(result, ReservationResult::Refused);
        pause("reservation-refused", None);
    } else if mode == "force-loss" {
        let submitted = RefCell::new(None);
        let result = qualify_first_reservation(
            &root,
            &selected,
            |proved, lock| {
                let reservation = proposal(proved, lock);
                *submitted.borrow_mut() = Some(reservation.clone());
                reservation
            },
            &|point| {
                let submitted = submitted.borrow();
                let reservation = submitted.as_ref().unwrap();
                trace(point, reservation);
                pause(
                    point,
                    Some(&serde_json::to_value(&reservation.request.binding).unwrap()),
                );
                if point == "reservation-after-commit" {
                    // Closing an ordinary descriptor on this inode drops the
                    // process-wide SQLite POSIX reservation. The original owner must
                    // report uncertainty despite the already durable custody row.
                    drop(
                        std::fs::File::open(root.join("campaign-reviewed-materials.sqlite3"))
                            .unwrap(),
                    );
                }
            },
        );
        assert_eq!(result, ReservationResult::Uncertain);
        pause("reservation-uncertain", None);
    } else {
        assert!(matches!(
            mode.as_str(),
            "reserve" | "reserve-withheld" | "reserve-recorded"
        ));
        let binding = check(&root, &selected, &|| true).ok().unwrap().binding;
        let peer_binding = check(&root, &peer, &|| true).ok().unwrap().binding;
        assert_eq!(binding.content_digest, peer_binding.content_digest);
        assert_ne!(binding.file_version_id, peer_binding.file_version_id);
        assert_eq!(
            check(&root, &reference(0, false), &|| true)
                .ok()
                .unwrap()
                .binding,
            binding
        );
        if mode == "reserve-recorded" {
            exercise_passages(&root, goal, &receipts, true);
            // Exercise a crossed proposal with a real, already attributable
            // lock. Never create an ownerless lock in a pristine control.
            assert_eq!(
                qualify_first_reservation(
                    &root,
                    &selected,
                    |_, lock| proposal(&peer_binding, lock),
                    &|_| panic!("crossed original reached the commit")
                ),
                ReservationResult::Refused
            );
        }
        let empty = read(&selected).expect("intact unused custody");
        assert!(
            empty.operation.is_none()
                && empty.latest_for_binding.is_none()
                && empty.store.is_none()
        );
        let submitted = RefCell::new(None);
        let result = qualify_first_reservation(
            &root,
            &reference(0, false),
            |proved, lock| {
                assert_eq!(proved, &binding);
                let reservation = proposal(proved, lock);
                *submitted.borrow_mut() = Some(reservation.clone());
                reservation
            },
            &|point| {
                trace(point, submitted.borrow().as_ref().unwrap());
                pause(point, Some(&serde_json::to_value(&binding).unwrap()));
            },
        );
        after_confirmation(
            &mode,
            result,
            || {
                // The actual qualification returned and released its owners.
                // A separate process must recover the withheld result.
                trace(
                    "reservation-before-reply",
                    submitted.borrow().as_ref().unwrap(),
                );
                pause(
                    "reservation-before-reply",
                    Some(&serde_json::to_value(&binding).unwrap()),
                );
                panic!("the withheld producer must be interrupted without a reply");
            },
            || {
                let custody = read(&selected).expect("committed custody");
                let entry = custody.operation.expect("exact submitted operation");
                assert_eq!(&entry.reservation, submitted.borrow().as_ref().unwrap());
                assert_eq!(entry.phase, ReservationPhase::Unpublished);
                assert_eq!(custody.latest_for_binding, Some(entry));
                assert_eq!(
                    qualify_first_reservation(
                        &root,
                        &peer,
                        |proved, lock| {
                            let mut reservation = proposal(proved, lock);
                            reservation.request.operation_id = "competing-first-reservation".into();
                            reservation.attempt_id = "competing-first-attempt".into();
                            reservation
                        },
                        &|_| panic!("first custody already consumed")
                    ),
                    ReservationResult::Refused
                );
                assert_eq!(
                    read_first_reservation(&root, &peer, "competing-first-reservation")
                        .unwrap()
                        .operation,
                    None
                );
                pause(
                    "reservation-confirmed",
                    Some(&serde_json::to_value(&binding).unwrap()),
                );
            },
        );
    }
    let child = root.join("saved-cv-inspection");
    assert!(verify_reservation_completion(
        &child,
        FirstReservationCompletion::for_mode(&mode),
        || {
            use super::ordinary::inspection::passages::qualify_recorded_reservation;
            // Keep the original value across the pause, without retaining its
            // descriptors. Reopen through the ordinary owner and compare the
            // whole provision, reservation and both completed file witnesses.
            recorded.as_ref().is_some_and(|expected| {
                qualify_recorded_reservation(&root, &selected).ok().as_ref() == Some(expected)
            })
        },
    ));
    println!("FIRST RESERVATION COMPLETE");
}

#[path = "ordinary_inspection_actor_tests.rs"]
mod tests;
