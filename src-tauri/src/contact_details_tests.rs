use super::*;
use std::process::{Child, Command, Stdio};

const FIRST: &str = "123e4567-e89b-42d3-a456-426614174000";
const SECOND: &str = "123e4567-e89b-42d3-a456-426614174001";
const THIRD: &str = "123e4567-e89b-42d3-a456-426614174002";

fn typed(name: &str) -> TypedDetails {
    TypedDetails {
        name: name.into(),
        email: "  rowan@example.invalid ".into(),
        phone: "+00 000 000".into(),
        place: "Example Harbour".into(),
        lines: vec!["".into(), "example.invalid/rowan".into(), " ".into()],
    }
}

fn input(request: &str, replaces: Option<&str>, details: TypedDetails) -> SaveInput {
    SaveInput {
        request_id: request.into(),
        replaces: replaces.map(Into::into),
        details,
    }
}

fn saved(stored: Stored) -> Record {
    match stored {
        Stored::Saved { record } => record,
        other => panic!("not saved: {other:?}"),
    }
}

fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn details_are_saved_changed_and_cleared_without_touching_other_files() {
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path();
    fs::write(folder.join("career-profile.sqlite3"), b"left alone").unwrap();
    let first = saved(save(folder, &input(FIRST, None, typed(" Rowan Vale "))).unwrap());
    assert_eq!(first.revision, FIRST);
    assert_eq!(first.details.name.as_deref(), Some("Rowan Vale"));
    assert_eq!(
        first.details.email.as_deref(),
        Some("rowan@example.invalid")
    );
    assert_eq!(first.details.lines, ["example.invalid/rowan"]);
    assert_eq!(saved(read(folder)), first);

    let mut changed = typed("Rowan Vale-Ng");
    changed.phone.clear();
    let second = saved(save(folder, &input(SECOND, Some(FIRST), changed)).unwrap());
    assert_eq!(second.details.phone, None);
    assert!(
        !String::from_utf8(fs::read(folder.join(FILE)).unwrap())
            .unwrap()
            .contains("phone")
    );

    let empty = TypedDetails {
        name: String::new(),
        email: String::new(),
        phone: String::new(),
        place: String::new(),
        lines: vec![],
    };
    saved(save(folder, &input(THIRD, Some(SECOND), empty)).unwrap());
    assert_eq!(saved(read(folder)).details, Details::default());
    assert_eq!(names(folder), ["career-profile.sqlite3", FILE, LOCK]);
    assert_eq!(
        fs::read(folder.join("career-profile.sqlite3")).unwrap(),
        b"left alone"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for name in [FILE, LOCK] {
            let mode = fs::metadata(folder.join(name))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o077, 0, "{name} is private");
        }
    }
}

#[test]
fn reading_creates_no_file_or_folder() {
    let folder = tempfile::tempdir().unwrap();
    assert_eq!(read(folder.path()), Stored::None);
    assert_eq!(names(folder.path()), Vec::<String>::new());
    let missing = folder.path().join("not-made");
    assert_eq!(read(&missing), Stored::None);
    assert!(!missing.exists());
}

#[test]
fn values_keep_every_script_and_refuse_hidden_controls() {
    for name in [
        "Zoë Ångström",
        "Zoe\u{308}",
        "O'Neil & <Daughters>",
        "نور الهدى",
        "דנה לוי",
        "می\u{200c}نا",
        "क्\u{200d}ष",
        "林小雨",
        "\u{200f}Noor",
    ] {
        let mut details = typed(name);
        details.lines = vec![name.into()];
        let normalized = normalize(&details).unwrap();
        assert_eq!(normalized.name.as_deref(), Some(name));
        assert_eq!(normalized.lines, [name]);
    }
    for hidden in [
        '\t', '\n', '\u{0}', '\u{85}', '\u{2028}', '\u{2029}', '\u{202e}', '\u{2066}', '\u{fffe}',
        '\u{ffff}',
    ] {
        let refused = normalize(&typed(&format!("Row{hidden}an"))).unwrap_err();
        assert_eq!(refused, Refusal::field(Field::Name), "{hidden:?}");
    }
}

#[test]
fn each_limit_counts_characters_and_the_contact_lines_share_one() {
    let long = |length: usize| "é".repeat(length);
    let empty = || TypedDetails {
        name: String::new(),
        email: String::new(),
        phone: String::new(),
        place: String::new(),
        lines: vec![String::new(); 3],
    };
    type Set = fn(&mut TypedDetails, String);
    let limits: [(Field, usize, Set); 7] = [
        (Field::Name, 150, |d, v| d.name = v),
        (Field::Email, 254, |d, v| d.email = v),
        (Field::Phone, 60, |d, v| d.phone = v),
        (Field::Place, 150, |d, v| d.place = v),
        (Field::Line1, 200, |d, v| d.lines[0] = v),
        (Field::Line2, 200, |d, v| d.lines[1] = v),
        (Field::Line3, 200, |d, v| d.lines[2] = v),
    ];
    for (field, limit, set) in limits {
        let mut details = empty();
        set(&mut details, long(limit));
        normalize(&details).unwrap();
        set(&mut details, long(limit + 1));
        assert_eq!(normalize(&details).unwrap_err(), Refusal::field(field));
    }
    let mut details = empty();
    details.name = long(150);
    details.email = long(200);
    details.phone = long(60);
    details.place = long(137);
    details.lines[0] = long(200);
    // 597 characters and three line breaks.
    normalize(&details).unwrap();
    details.place.push('é');
    assert_eq!(
        normalize(&details).unwrap_err(),
        Refusal::field(Field::Together)
    );
    let mut extra = empty();
    extra.lines.push("fourth".into());
    assert_eq!(normalize(&extra).unwrap_err(), Refusal::field(Field::Line3));
}

#[test]
fn a_damaged_or_newer_file_is_reported_and_replaced_only_by_name() {
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path();
    let good = format!(
        r#"{{"version":"1","revision":"{FIRST}","savedAt":"2026-01-01T00:00:00.000Z","details":{{"name":"Rowan","lines":[]}}}}"#
    );
    fs::write(folder.join(FILE), &good).unwrap();
    saved(read(folder));
    for damaged in [
        String::new(),
        "{".into(),
        good.replace(r#""version":"1""#, r#""version":"2""#),
        good.replace(r#""name":"Rowan""#, r#""name":"Rowan","pager":"1""#),
        good.replace(r#""name":"Rowan""#, r#""name":null"#),
        good.replace("Rowan", " Rowan"),
        good.replace(FIRST, "not-an-id"),
        format!("{good}{}", " ".repeat(70_000)),
    ] {
        fs::write(folder.join(FILE), &damaged).unwrap();
        let Stored::Unreadable {
            replaces: Some(name),
            ..
        } = read(folder)
        else {
            panic!("accepted {:.120}", damaged)
        };
        for wrong in [None, Some(FIRST), Some("unreadable:other")] {
            let refused = save(folder, &input(SECOND, wrong, typed("Rowan"))).unwrap_err();
            assert_eq!(refused.code, Code::Changed);
        }
        assert_eq!(fs::read(folder.join(FILE)).unwrap(), damaged.as_bytes());
        saved(save(folder, &input(SECOND, Some(&name), typed("Rowan"))).unwrap());
    }
}

#[test]
fn a_file_which_cannot_be_opened_is_left_as_it_is() {
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path();
    fs::create_dir(folder.join(FILE)).unwrap();
    assert_eq!(read(folder), unopened(Some(Cause::InTheWay)));
    let refused = save(folder, &input(FIRST, None, typed("Rowan"))).unwrap_err();
    assert_eq!(refused, Refusal::not_written(Some(Cause::InTheWay)));
    assert!(folder.join(FILE).is_dir());
}

#[test]
fn a_folder_or_link_in_any_of_the_three_places_is_named_and_left_alone() {
    for name in [FILE, UNFINISHED, LOCK] {
        let folder = tempfile::tempdir().unwrap();
        let folder = folder.path();
        fs::create_dir(folder.join(name)).unwrap();
        let refused = save(folder, &input(FIRST, None, typed("Rowan"))).unwrap_err();
        assert_eq!(
            refused,
            Refusal::not_written(Some(Cause::InTheWay)),
            "{name}"
        );
        assert_eq!(names(folder), [name]);
        #[cfg(unix)]
        {
            fs::remove_dir(folder.join(name)).unwrap();
            std::os::unix::fs::symlink("elsewhere", folder.join(name)).unwrap();
            let refused = save(folder, &input(FIRST, None, typed("Rowan"))).unwrap_err();
            assert_eq!(
                refused,
                Refusal::not_written(Some(Cause::InTheWay)),
                "{name}"
            );
            assert_eq!(names(folder), [name]);
        }
    }
    // A file where the data folder belongs.
    let folder = tempfile::tempdir().unwrap();
    let blocked = folder.path().join("data");
    fs::write(&blocked, b"").unwrap();
    let refused = save(&blocked, &input(FIRST, None, typed("Rowan"))).unwrap_err();
    assert_eq!(refused, Refusal::not_written(Some(Cause::InTheWay)));
}

#[cfg(unix)]
#[test]
fn a_missing_permission_is_named_and_the_saved_details_stay() {
    use std::os::unix::fs::PermissionsExt;
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path();
    saved(save(folder, &input(FIRST, None, typed("Rowan"))).unwrap());
    let mode = |path: &Path, mode| {
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    };
    mode(folder, 0o500);
    let refused = save(folder, &input(SECOND, Some(FIRST), typed("Other")));
    mode(folder, 0o700);
    assert_eq!(
        refused,
        Err(Refusal::not_written(Some(Cause::NoPermission)))
    );
    assert_eq!(saved(read(folder)).revision, FIRST);

    mode(&folder.join(FILE), 0o000);
    let shut = read(folder);
    let refused = save(folder, &input(SECOND, Some(FIRST), typed("Other")));
    mode(&folder.join(FILE), 0o600);
    assert_eq!(shut, unopened(Some(Cause::NoPermission)));
    assert_eq!(
        refused,
        Err(Refusal::not_written(Some(Cause::NoPermission)))
    );
    assert_eq!(saved(read(folder)).revision, FIRST);
}

#[test]
fn the_system_errors_of_a_full_disk_and_a_refused_access_are_told_apart() {
    #[cfg(unix)]
    let errors = [
        (libc::ENOSPC, Some(Cause::DiskFull)),
        (libc::EDQUOT, Some(Cause::DiskFull)),
        (libc::EACCES, Some(Cause::NoPermission)),
        (libc::EPERM, Some(Cause::NoPermission)),
        (libc::EROFS, Some(Cause::NoPermission)),
        (libc::EIO, None),
    ];
    // ERROR_DISK_FULL, ERROR_ACCESS_DENIED and ERROR_CRC.
    #[cfg(windows)]
    let errors = [
        (112, Some(Cause::DiskFull)),
        (5, Some(Cause::NoPermission)),
        (23, None),
    ];
    for (code, cause) in errors {
        assert_eq!(
            cause_of(&io::Error::from_raw_os_error(code)),
            cause,
            "{code}"
        );
    }
}

#[test]
fn a_value_without_any_visible_character_is_not_filled_in() {
    for nothing in [
        "\u{200d}",
        "\u{200c}\u{200f}",
        " \u{2800} ",
        "\u{3164}\u{ad}",
        "\u{feff}",
        "\u{2060}\u{a0}\u{180e}",
    ] {
        let mut details = typed(nothing);
        details.lines = vec![nothing.into(), "kept".into()];
        let normalized = normalize(&details).unwrap();
        assert_eq!(normalized.name, None, "{nothing:?}");
        assert_eq!(normalized.lines, ["kept"], "{nothing:?}");
        // Nor can a record or a document block hold one.
        let held = Details {
            name: Some(nothing.trim().into()),
            lines: Vec::new(),
            ..Details::default()
        };
        assert!(DocumentDetails::of(&held).is_none(), "{nothing:?}");
    }
}

#[test]
fn a_repeated_request_writes_nothing_and_an_older_revision_is_refused() {
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path();
    let request = input(FIRST, None, typed("Rowan"));
    let first = save(folder, &request).unwrap();
    let bytes = fs::read(folder.join(FILE)).unwrap();
    std::thread::sleep(Duration::from_millis(5));
    assert_eq!(save(folder, &request).unwrap(), first);
    assert_eq!(fs::read(folder.join(FILE)).unwrap(), bytes);
    for replaces in [None, Some(SECOND)] {
        let refused = save(folder, &input(THIRD, replaces, typed("Other"))).unwrap_err();
        assert_eq!(refused.code, Code::Changed);
    }
    // The same request with other words is not a repeat.
    let refused = save(folder, &input(FIRST, None, typed("Other"))).unwrap_err();
    assert_eq!(refused.code, Code::Changed);
    assert_eq!(fs::read(folder.join(FILE)).unwrap(), bytes);
}

#[test]
fn a_save_which_cannot_take_the_lock_writes_nothing() {
    let folder = tempfile::tempdir().unwrap();
    let held = lock(folder.path()).unwrap();
    let refused = save(folder.path(), &input(FIRST, None, typed("Rowan"))).unwrap_err();
    assert_eq!(refused.code, Code::NotWritten);
    assert_eq!(read(folder.path()), Stored::None);
    drop(held);
    crate::lock_release::wait_for_lock_release(&folder.path().join(LOCK));
    saved(save(folder.path(), &input(FIRST, None, typed("Rowan"))).unwrap());
}

/// Another process which saves from the folder it is started in, and waits
/// just before it replaces the file until `go` appears there.
#[test]
#[ignore = "started by the tests which need a second process"]
fn save_in_a_second_process() {
    let input: SaveInput = serde_json::from_reader(std::io::stdin()).unwrap();
    let outcome = save_pausing(Path::new("."), &input, || {
        fs::write("holding", b"").unwrap();
        wait_for(Path::new("go"));
    });
    println!(
        "outcome:{}",
        match outcome {
            Ok(_) => "saved",
            Err(_) => "refused",
        }
    );
}

fn wait_for(path: &Path) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while !path.exists() {
        assert!(Instant::now() < deadline, "{} never came", path.display());
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn second_process(folder: &Path, input: &SaveInput) -> Child {
    let module = module_path!().split_once("::").unwrap().1;
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--ignored",
            "--nocapture",
            "--exact",
            &format!("{module}::save_in_a_second_process"),
        ])
        .current_dir(folder)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    serde_json::to_writer(child.stdin.take().unwrap(), input).unwrap();
    wait_for(&folder.join("holding"));
    child
}

#[test]
fn of_two_processes_saving_from_one_revision_one_wins_and_the_other_is_told() {
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path();
    saved(save(folder, &input(FIRST, None, typed("Rowan"))).unwrap());
    let child = second_process(folder, &input(SECOND, Some(FIRST), typed("Other process")));
    let here = input(THIRD, Some(FIRST), typed("This process"));
    let outcome = std::thread::scope(|scope| {
        let waiting = scope.spawn(|| save(folder, &here));
        std::thread::sleep(Duration::from_millis(100));
        // Without the lock this save would already have replaced the file.
        assert!(!waiting.is_finished());
        fs::write(folder.join("go"), b"").unwrap();
        waiting.join().unwrap()
    });
    let output = child.wait_with_output().unwrap();
    assert!(String::from_utf8_lossy(&output.stdout).contains("outcome:saved"));
    assert_eq!(outcome.unwrap_err().code, Code::Changed);
    assert_eq!(
        saved(read(folder)).details.name.as_deref(),
        Some("Other process")
    );
}

#[test]
fn a_process_stopped_during_a_save_leaves_the_old_details() {
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path();
    let old = saved(save(folder, &input(FIRST, None, typed("Rowan"))).unwrap());
    let mut child = second_process(folder, &input(SECOND, Some(FIRST), typed("Stopped")));
    child.kill().unwrap();
    child.wait().unwrap();
    assert!(folder.join(UNFINISHED).exists());
    assert_eq!(saved(read(folder)), old);
    saved(save(folder, &input(THIRD, Some(FIRST), typed("Later"))).unwrap());
    assert!(!folder.join(UNFINISHED).exists());
    assert_eq!(saved(read(folder)).details.name.as_deref(), Some("Later"));
}

#[test]
fn a_document_holds_saved_details_in_one_closed_form_and_never_an_empty_one() {
    assert_eq!(DocumentDetails::of(&Details::default()), None);
    let details = Details {
        name: Some("Noor Placeholder".into()),
        lines: Vec::new(),
        ..Details::default()
    };
    let block = DocumentDetails::of(&details).unwrap();
    assert_eq!(block.details(), &details);
    let written = serde_json::to_string(&block).unwrap();
    assert_eq!(
        written,
        r#"{"version":"1","name":"Noor Placeholder","lines":[]}"#
    );
    assert_eq!(
        serde_json::from_str::<DocumentDetails>(&written).unwrap(),
        block
    );
    for refused in [
        r#"{"version":"1","lines":[]}"#,
        r#"{"version":"1","name":"Noor Placeholder"}"#,
        r#"{"name":"Noor Placeholder","lines":[]}"#,
        r#"{"version":"2","name":"Noor Placeholder","lines":[]}"#,
        r#"{"version":"1","name":" Noor","lines":[]}"#,
        r#"{"version":"1","name":"","lines":[]}"#,
        r#"{"version":"1","name":"Noor","lines":[""]}"#,
        r#"{"version":"1","name":"Noor","lines":[],"colour":"blue"}"#,
    ] {
        assert!(
            serde_json::from_str::<DocumentDetails>(refused).is_err(),
            "{refused}"
        );
    }
    let later = r#"{"contactDetails":{"version":"2"}}"#;
    assert!(from_later_version(later, ""));
    assert!(from_later_version(
        &format!(r#"{{"draft":{later}}}"#),
        "/draft"
    ));
    for this_version in [
        written.as_str(),
        r#"{"contactDetails":{"version":"1"}}"#,
        "{",
    ] {
        assert!(!from_later_version(this_version, ""), "{this_version}");
    }
}
