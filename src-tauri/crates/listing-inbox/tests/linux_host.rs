#![cfg(target_os = "linux")]
use listing_inbox::{Inbox, host::PAIRING_FILENAME};
use serde_json::{Value, json};
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::process::{Command, Output, Stdio};
use std::{fs, path::Path};
use tempfile::tempdir;
use uuid::Uuid;

const ORIGIN: &str = "chrome-extension://abcdefghijklmnopabcdefghijklmnop/";
fn launch(xdg: &Path, origin: &str, message: &Value) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_kareero-listing-host"));
    command.env_clear().env("XDG_DATA_HOME", xdg).arg(origin);
    framed(&mut command, message)
}

fn framed(command: &mut Command, message: &Value) -> Output {
    let bytes = serde_json::to_vec(message).unwrap();
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let frame = [&(bytes.len() as u32).to_ne_bytes()[..], &bytes].concat();
    // A pairing refusal may exit before reading the frame.
    let _ = input.write_all(&frame);
    drop(input);
    child.wait_with_output().unwrap()
}
fn decode(output: Output) -> Value {
    assert!(output.status.success());
    let (length, bytes) = output.stdout.split_at(4);
    assert_eq!(
        u32::from_ne_bytes(length.try_into().unwrap()) as usize,
        bytes.len()
    );
    serde_json::from_slice(bytes).unwrap()
}

#[test]
fn normal_executable_and_desktop_store_share_only_the_owned_pair_and_reviewed_listing() {
    let home = tempdir().unwrap();
    let dir = home.path().join("com.ejupilabs.kareero");
    fs::create_dir(&dir).unwrap();
    let pair = dir.join(PAIRING_FILENAME);
    let operation = Uuid::new_v4().to_string();
    let exchange = Uuid::new_v4().to_string();
    let digest = "77c8c396f7c2bdffacaaa768f783eb828466be43522b6c434c34debd6f0be55e";
    let payload = json!({"schemaVersion":1,"source":{"kind":"odoo-recruitment","origin":"http://127.0.0.1:18669","listingId":"1",
        "originalUrl":"http://127.0.0.1:18669/jobs/kareero-fixture-synthetic-research-associate-1"},
        "title":"Kareero Fixture — Synthetic Research Associate","employer":null,
        "excerpt":"Synthetic vacancy for the local Kareero recruitment fixture.","observedAt":"2026-11-30T12:00:00Z"});
    let send = json!({"version":1,"kind":"SUBMIT","operationId":operation,"exchangeId":exchange,"payloadSha256":digest,"payload":payload});
    assert!(!launch(home.path(), ORIGIN, &send).status.success());
    fs::write(&pair, ORIGIN).unwrap();
    fs::set_permissions(&pair, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(!launch(home.path(), ORIGIN, &send).status.success());
    fs::set_permissions(&pair, fs::Permissions::from_mode(0o600)).unwrap();
    assert!(
        !launch(
            home.path(),
            "chrome-extension://bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb/",
            &send
        )
        .status
        .success()
    );
    let saved = decode(launch(home.path(), ORIGIN, &send));
    assert_eq!(saved["outcome"], "COMMITTED");
    assert_eq!(saved["committedExchangeId"], exchange);
    assert_eq!(saved["payloadSha256"], digest);
    let inbox = Inbox::new(&dir);
    let pending = inbox.pending().unwrap().unwrap();
    assert_eq!(serde_json::to_value(&pending.payload).unwrap(), payload);
    assert_eq!(
        fs::metadata(dir.join("browser-listings.sqlite3"))
            .unwrap()
            .permissions()
            .mode()
            & 0o077,
        0
    );
    let status = || json!({"version":1,"kind":"STATUS","operationId":operation,"exchangeId":Uuid::new_v4().to_string(),"payloadSha256":digest});
    let fresh = decode(launch(home.path(), ORIGIN, &status()));
    assert_eq!(fresh["currentSlot"]["state"], "MATCHING_CURRENT");
    let goal = Uuid::new_v4().to_string();
    inbox
        .assign(&pending.commit_receipt_id, &operation, digest, &goal)
        .unwrap();
    let attached = decode(launch(home.path(), ORIGIN, &status()));
    assert_eq!(attached["outcome"], "RECORDED_FOR_THIS_SEND");
    assert_eq!(attached["currentSlot"]["state"], "EMPTY");
    assert_eq!(attached["commitReceiptId"], saved["commitReceiptId"]);
    assert_eq!(
        decode(launch(home.path(), ORIGIN, &send))["outcome"],
        "RECORDED_FOR_THIS_SEND"
    );
    assert!(inbox.pending().unwrap().is_none());
    assert_eq!(inbox.for_goal(&goal).unwrap().len(), 1);
}

#[test]
fn installed_helper_records_a_check_without_an_inbox_and_then_refuses_that_send() {
    let home = tempdir().unwrap();
    let dir = home.path().join("com.ejupilabs.kareero");
    fs::create_dir(&dir).unwrap();
    let pair = dir.join(PAIRING_FILENAME);
    fs::write(&pair, ORIGIN).unwrap();
    fs::set_permissions(&pair, fs::Permissions::from_mode(0o600)).unwrap();
    let operation = Uuid::new_v4().to_string();
    let digest = "77c8c396f7c2bdffacaaa768f783eb828466be43522b6c434c34debd6f0be55e";
    let payload = json!({"schemaVersion":1,"source":{"kind":"odoo-recruitment","origin":"http://127.0.0.1:18669","listingId":"1",
        "originalUrl":"http://127.0.0.1:18669/jobs/kareero-fixture-synthetic-research-associate-1"},
        "title":"Kareero Fixture — Synthetic Research Associate","employer":null,
        "excerpt":"Synthetic vacancy for the local Kareero recruitment fixture.","observedAt":"2026-11-30T12:00:00Z"});
    let send = json!({"version":1,"kind":"SUBMIT","operationId":operation,"exchangeId":Uuid::new_v4().to_string(),
        "payloadSha256":digest,"payload":payload});
    let check = json!({"version":1,"kind":"STATUS","operationId":operation,"exchangeId":Uuid::new_v4().to_string(),
        "payloadSha256":digest});
    let file = dir.join("browser-listings.sqlite3");
    assert!(!file.exists());

    let checked = decode(launch(home.path(), ORIGIN, &check));
    assert_eq!(checked["outcome"], "VERIFIED_EMPTY_NOT_COMMITTED");
    assert_eq!(checked["currentSlot"]["state"], "EMPTY");
    assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o077, 0);

    let late = decode(launch(home.path(), ORIGIN, &send));
    assert_eq!(late["outcome"], "UNAVAILABLE");
    assert!(Inbox::new(&dir).pending().unwrap().is_none());
    // The helper could have saved it: the retry which the check allows does.
    let mut retry = send;
    retry["exchangeId"] = checked["retryExchangeId"].clone();
    assert_eq!(
        decode(launch(home.path(), ORIGIN, &retry))["outcome"],
        "COMMITTED"
    );
}

#[test]
fn framed_firefox_call_requires_both_mozilla_arguments_and_the_exact_registered_host() {
    use sha2::{Digest, Sha256};
    use std::ffi::OsStr;
    use std::os::unix::fs::MetadataExt;
    fn identity(path: &Path) -> Value {
        let meta = fs::metadata(path).unwrap();
        json!([
            meta.dev(),
            meta.ino(),
            format!("{:x}", Sha256::digest(fs::read(path).unwrap()))
        ])
    }

    // Test registration in an isolated home that no Firefox process uses.
    let temp = tempdir().unwrap();
    let home = temp.path();
    let data = home.join("data");
    let app = data.join("com.ejupilabs.kareero");
    let binary = app.join("native-messaging/kareero-listing-host");
    let manifest = home.join(".mozilla/native-messaging-hosts/com.ejupilabs.kareero.listing.json");
    let pair = app.join(PAIRING_FILENAME);
    let addon = "listing-inbox@kareero.org";
    let principal = format!("firefox-addon:{addon}");
    for path in [&binary, &manifest] {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
    }
    fs::copy(env!("CARGO_BIN_EXE_kareero-listing-host"), &binary).unwrap();
    fs::set_permissions(&binary, fs::Permissions::from_mode(0o700)).unwrap();
    fs::write(&pair, format!("{principal}\n")).unwrap();
    fs::set_permissions(&pair, fs::Permissions::from_mode(0o600)).unwrap();
    fs::write(&manifest, serde_json::to_vec(&json!({
        "name":"com.ejupilabs.kareero.listing","description":"Review a browser listing in Kareero",
        "path":binary,"type":"stdio","allowed_extensions":[addon]
    })).unwrap()).unwrap();
    fs::set_permissions(&manifest, fs::Permissions::from_mode(0o600)).unwrap();
    let record_path = app.join("listing-host-install.json");
    let record = json!({"version":1,"id":Uuid::new_v4().to_string(),"browser":"firefox",
        "origin":principal,"manifestPath":manifest,"files":{
            "manifest":identity(&manifest),"executable":identity(&binary),"pairing":identity(&pair)}});
    fs::write(&record_path, serde_json::to_vec(&record).unwrap()).unwrap();
    fs::set_permissions(&record_path, fs::Permissions::from_mode(0o600)).unwrap();

    let request = json!({"version":1,"kind":"STATUS","operationId":Uuid::new_v4().to_string(),
        "exchangeId":Uuid::new_v4().to_string(),"payloadSha256":"77c8c396f7c2bdffacaaa768f783eb828466be43522b6c434c34debd6f0be55e"});
    let run = |args: &[&OsStr]| {
        let mut command = Command::new(&binary);
        command
            .env_clear()
            .env("HOME", home)
            .env("XDG_DATA_HOME", &data)
            .args(args);
        framed(&mut command, &request)
    };
    for invalid in [
        vec![],
        vec![OsStr::new(&principal)],
        vec![manifest.as_os_str()],
        vec![
            manifest.as_os_str(),
            OsStr::new("listing-preview@kareero.org"),
        ],
        vec![OsStr::new("foreign-manifest"), OsStr::new(addon)],
        vec![manifest.as_os_str(), OsStr::new(addon), OsStr::new("extra")],
        vec![OsStr::new(ORIGIN)],
    ] {
        let refused = run(&invalid);
        assert!(!refused.status.success());
        assert!(refused.stdout.is_empty());
        assert!(!app.join("browser-listings.sqlite3").exists());
    }
    let reply = decode(run(&[manifest.as_os_str(), OsStr::new(addon)]));
    assert_eq!(reply["operationId"], request["operationId"]);
    assert_eq!(reply["outcome"], "VERIFIED_EMPTY_NOT_COMMITTED");
    assert_eq!(reply["currentSlot"]["state"], "EMPTY");
    assert!(app.join("browser-listings.sqlite3").exists());
}
